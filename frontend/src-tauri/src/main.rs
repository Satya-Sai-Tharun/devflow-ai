//! The desktop app (ADR 0012): the web export in a window, with the token and every request here.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod client;

use std::collections::HashSet;
use std::net::TcpListener;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use keyring::v1::Entry;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::ipc::Channel;

const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// Follows that the page has stopped.
static STOPPED: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(Mutex::default);

/// One keychain entry holds the server and, while signed in, the token.
fn entry() -> Result<Entry, String> {
    Entry::new("DevFlow AI", "session").map_err(|_| "The keychain is not available.".to_owned())
}

fn saved() -> Value {
    entry()
        .ok()
        .and_then(|entry| entry.get_password().ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

fn save(value: &Value) -> Result<(), String> {
    entry()?
        .set_password(&value.to_string())
        .map_err(|_| "Could not write to the keychain.".to_owned())
}

fn session() -> Option<(String, String, String)> {
    let saved = saved();
    let text = |name: &str| saved[name].as_str().map(str::to_owned);
    Some((text("server")?, text("token")?, text("token_id")?))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "The app failed to do that.".to_owned())?
}

#[tauri::command]
fn server() -> Option<String> {
    saved()["server"].as_str().map(str::to_owned)
}

#[tauri::command]
async fn sign_in(server: String) -> Result<(), String> {
    blocking(move || {
        let base = client::server_address(&server)
            .ok_or("Use https://HOST, or http:// for a server on this computer.")?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| "Could not open a port.")?;
        let port = listener
            .local_addr()
            .map_err(|_| "Could not open a port.")?
            .port();
        let (verifier, state) = (client::secret()?, client::secret()?);
        let challenge = client::digest(&verifier);
        open::that(format!(
            "{base}/connect/?port={port}&challenge={challenge}&state={state}"
        ))
        .map_err(|_| "Could not open the browser.")?;
        let code = client::wait_for_code(listener, &state, PATIENCE)
            .ok_or("Sign-in was not finished in the browser.")?;
        let body = json!({"code": code, "code_verifier": verifier});
        let reply = client::call(
            &base,
            None,
            "POST",
            "/api/v1/native/token",
            Some(&body),
            None,
        )?;
        let (Some(token), Some(token_id)) = (
            reply.body["token"].as_str(),
            reply.body["token_id"].as_str(),
        ) else {
            return Err("The server refused the sign-in. Try again.".to_owned());
        };
        save(&json!({"server": base, "token": token, "token_id": token_id}))
    })
    .await
}

#[tauri::command]
async fn sign_out() -> Result<(), String> {
    blocking(|| {
        let Some((base, token, token_id)) = session() else {
            return Ok(());
        };
        let path = format!("/api/v1/tokens/{token_id}");
        let reply = client::call(&base, Some(&token), "DELETE", &path, None, None)?;
        // 401: it is already gone. Anything else leaves it alive, so keep it and say so.
        if !matches!(reply.status, 204 | 401) {
            return Err("The server did not revoke the sign-in.".to_owned());
        }
        save(&json!({"server": base}))
    })
    .await
}

#[derive(Serialize)]
struct Answer {
    status: u16,
    body: Value,
    retry_after: Option<String>,
}

#[tauri::command]
async fn api(
    method: String,
    path: String,
    body: Option<Value>,
    key: Option<String>,
) -> Result<Answer, String> {
    blocking(move || {
        if !client::allowed(&method, &path) {
            return Err("That request is not allowed.".to_owned());
        }
        let Some((base, token, _)) = session() else {
            return Ok(Answer {
                status: 401,
                body: Value::Null,
                retry_after: None,
            });
        };
        let reply = client::call(
            &base,
            Some(&token),
            &method,
            &path,
            body.as_ref(),
            key.as_deref(),
        )?;
        Ok(Answer {
            status: reply.status,
            body: reply.body,
            retry_after: reply.retry_after,
        })
    })
    .await
}

#[derive(Serialize, Clone)]
struct Message {
    kind: &'static str,
    event: String,
    id: String,
    data: String,
}

impl Message {
    fn of(kind: &'static str) -> Self {
        Self {
            kind,
            event: String::new(),
            id: String::new(),
            data: String::new(),
        }
    }
}

#[tauri::command]
fn follow(id: u32, path: String, channel: Channel<Message>) {
    // ponytail: a stopped follow ends at the server's next keep-alive, not at once.
    std::thread::spawn(move || {
        let stopped = || STOPPED.lock().is_ok_and(|set| set.contains(&id));
        let opened = session()
            .filter(|_| client::allowed("GET", &path))
            .and_then(|(base, token, _)| client::stream(&base, &token, &path));
        if let Some(reader) = opened {
            let _ = channel.send(Message::of("open"));
            client::frames(reader, |frame| {
                if stopped() {
                    return false;
                }
                frame.data.is_empty()
                    || channel
                        .send(Message {
                            kind: "event",
                            event: frame.event,
                            id: frame.id,
                            data: frame.data,
                        })
                        .is_ok()
            });
        }
        if !stopped() {
            let _ = channel.send(Message::of("error"));
        }
    });
}

#[tauri::command]
fn unfollow(id: u32) {
    if let Ok(mut set) = STOPPED.lock() {
        set.insert(id);
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            server, sign_in, sign_out, api, follow, unfollow
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
