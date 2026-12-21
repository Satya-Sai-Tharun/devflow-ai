//! `devflow`: a client of the DevFlow API. It only speaks HTTP and holds no business logic.
//! Configuration comes from the process environment only. No file is written, and the only files
//! read are the ones `upload` and `submit --check` name.
use std::io::{BufRead, BufReader, IsTerminal, Read};
use std::net::IpAddr;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::http::{Request, Uri, header};

const USAGE: &str = "usage:
  devflow login USERNAME [--scope read|write] [--days N]
  devflow submit PROMPT [--check FILE.py] [--key KEY]
  devflow list
  devflow get TASK_ID
  devflow watch TASK_ID
  devflow cancel TASK_ID [--reason TEXT]
  devflow retry TASK_ID [--key KEY]
  devflow approve|reject TASK_ID APPROVAL_ID [--reason TEXT]
  devflow revoke TOKEN_ID
  devflow files
  devflow upload PATH [--name NAME]
  devflow remove-file FILE_ID
environment: DEVFLOW_TOKEN (from login), DEVFLOW_API_URL (default http://127.0.0.1:8000)";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("devflow: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    if args.is_empty() {
        return Err(USAGE.into());
    }
    let command = args.remove(0);
    let api = Api::new(base_url(std::env::var("DEVFLOW_API_URL").ok().as_deref())?);
    let reason = |args: &mut Vec<String>| take(args, "--reason");
    let output = match command.as_str() {
        "login" => {
            let scope = take(&mut args, "--scope")?.unwrap_or_else(|| "write".into());
            let days = match take(&mut args, "--days")? {
                Some(days) => Some(days.parse::<u32>().map_err(|_| USAGE)?),
                None => None,
            };
            let [username] = positional(args)?;
            return login(&api, &username, &scope, days);
        }
        "submit" => {
            let key = take(&mut args, "--key")?.unwrap_or_else(random_key);
            let check = take(&mut args, "--check")?;
            let [prompt] = positional(args)?;
            let headers = [("Idempotency-Key", key.as_str())];
            let mut body = json!({"prompt": prompt});
            if let Some(path) = check {
                body["check"] = read_text(&path, 16 * 1024, "the check is over 16 KiB")?.into();
            }
            api.call("POST", "/api/v1/tasks", &token()?, &headers, Some(body))
                .map_err(|error| {
                    format!("{error} (Idempotency-Key {key}; retry with --key {key})")
                })?
        }
        "retry" => {
            let key = take(&mut args, "--key")?.unwrap_or_else(random_key);
            let [task] = positional(args)?;
            let path = format!("/api/v1/tasks/{}/retry", id(&task)?);
            let headers = [("Idempotency-Key", key.as_str())];
            api.call("POST", &path, &token()?, &headers, Some(json!({})))
                .map_err(|error| {
                    format!("{error} (Idempotency-Key {key}; retry with --key {key})")
                })?
        }
        "list" => {
            let [] = positional(args)?;
            api.call("GET", "/api/v1/tasks", &token()?, &[], None)?
        }
        "get" => {
            let [task] = positional(args)?;
            let path = format!("/api/v1/tasks/{}", id(&task)?);
            api.call("GET", &path, &token()?, &[], None)?
        }
        "watch" => {
            let [task] = positional(args)?;
            let path = format!("/api/v1/tasks/{}/events", id(&task)?);
            return watch(&api, &path, &token()?);
        }
        "cancel" => {
            let reason = reason(&mut args)?;
            let [task] = positional(args)?;
            let path = format!("/api/v1/tasks/{}/cancel", id(&task)?);
            let body = reason.map_or_else(|| json!({}), |reason| json!({"reason": reason}));
            api.call("POST", &path, &token()?, &[], Some(body))?
        }
        "approve" | "reject" => {
            let reason = reason(&mut args)?;
            let [task, approval] = positional(args)?;
            let path = format!("/api/v1/tasks/{}/approval", id(&task)?);
            let mut body = json!({"approval_id": id(&approval)?, "decision": command});
            if let Some(reason) = reason {
                body["reason"] = reason.into();
            }
            api.call("POST", &path, &token()?, &[], Some(body))?
        }
        "files" => {
            let [] = positional(args)?;
            api.call("GET", "/api/v1/files", &token()?, &[], None)?
        }
        "upload" => {
            let name = take(&mut args, "--name")?;
            let [path] = positional(args)?;
            let body = upload(&path, name)?;
            api.call("POST", "/api/v1/files", &token()?, &[], Some(body))?
        }
        "remove-file" => {
            let [file_id] = positional(args)?;
            let path = format!("/api/v1/files/{}", id(&file_id)?);
            api.call("DELETE", &path, &token()?, &[], None)?
        }
        "revoke" => {
            let [token_id] = positional(args)?;
            let path = format!("/api/v1/tokens/{}", id(&token_id)?);
            api.call("DELETE", &path, &token()?, &[], None)?
        }
        _ => return Err(USAGE.into()),
    };
    if !output.body.is_null() {
        println!("{}", printable(&format!("{:#}", output.body)));
    }
    Ok(())
}

/// Signs in, creates a token, and always ends the session again.
fn login(api: &Api, username: &str, scope: &str, days: Option<u32>) -> Result<(), String> {
    let password = if std::io::stdin().is_terminal() {
        rpassword::prompt_password("Password: ").map_err(|_| "could not read the password")?
    } else {
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|_| "could not read the password")?;
        line.trim_end_matches(['\r', '\n']).to_owned()
    };
    let body = json!({"username": username, "password": password});
    let signed_in = api.call("POST", "/api/v1/session", "", &[], Some(body))?;
    let cookie = signed_in
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("session="))
        .ok_or("sign-in returned no session")?
        .to_owned();
    let session = [("Cookie", cookie.as_str())];
    let mut body = json!({"name": "devflow cli", "scope": scope});
    if let Some(days) = days {
        body["expires_in_days"] = days.into();
    }
    let created = api.call("POST", "/api/v1/tokens", "", &session, Some(body));
    if let Err(error) = api.call("DELETE", "/api/v1/session", "", &session, None) {
        eprintln!("devflow: warning: the sign-in session was not ended: {error}");
    }
    let created = created?.body;
    let token = created["token"]
        .as_str()
        .ok_or("no token in the response")?;
    let field = |name: &str| created[name].as_str().unwrap_or("?").to_owned();
    eprintln!(
        "token_id {} scope {} expires_at {}",
        field("token_id"),
        field("scope"),
        field("expires_at")
    );
    println!("{token}");
    Ok(())
}

/// JSON from the server holds model output. Control and text-direction characters are written as
/// `\uXXXX`, which means the same in JSON and cannot move the cursor or reorder the line.
fn printable(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        let hidden = matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if hidden || (c.is_control() && c != '\n') {
            out.push_str(&format!("\\u{:04x}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// Prints each event's `data` line. Succeeds only if the stream ends after a terminal event,
/// or after nothing but a terminal snapshot.
fn watch(api: &Api, path: &str, token: &str) -> Result<(), String> {
    let dropped = "the event stream dropped before the task finished";
    let mut resume = String::new();
    'connect: loop {
        let headers = [("Last-Event-ID", resume.clone())];
        let headers: Vec<(&str, &str)> = headers
            .iter()
            .filter(|(_, id)| !id.is_empty())
            .map(|(name, id)| (*name, id.as_str()))
            .collect();
        let response = api.send("GET", path, token, &headers, None, false)?;
        let (mut event, mut last) = (String::new(), String::new());
        for line in BufReader::new(response.into_body().into_reader()).lines() {
            let line = line.map_err(|_| dropped)?;
            if let Some(name) = line.strip_prefix("event:") {
                event = name.trim_start().to_owned();
            } else if let Some(id) = line.strip_prefix("id:") {
                resume = id.trim().to_owned();
            } else if let Some(data) = line.strip_prefix("data:") {
                let data = data.strip_prefix(' ').unwrap_or(data);
                println!("{}", printable(data));
                // A task whose events retention pruned streams only its snapshot.
                if event == "task.snapshot" {
                    let snapshot: Value = serde_json::from_str(data).unwrap_or(Value::Null);
                    if let Some(status) = snapshot["status"].as_str() {
                        event = format!("task.{status}");
                    }
                }
                if event == "task.stream_error" {
                    let error: Value = serde_json::from_str(data).unwrap_or(Value::Null);
                    let field = |name: &str| error[name].as_str().unwrap_or("?").to_owned();
                    // The server ends every stream at a maximum age; carry on from here.
                    if field("code") == "stream_expired" {
                        continue 'connect;
                    }
                    return Err(format!("{}: {}", field("code"), field("message")));
                }
            } else if line.is_empty() {
                last = std::mem::take(&mut event);
            }
        }
        return match last.as_str() {
            "task.completed" | "task.failed" | "task.cancelled" => Ok(()),
            _ => Err(dropped.into()),
        };
    }
}

fn token() -> Result<String, String> {
    std::env::var("DEVFLOW_TOKEN")
        .ok()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| "DEVFLOW_TOKEN is not set; create a token with `devflow login`".into())
}

/// A text file the user named, of at most `limit` bytes.
fn read_text(path: &str, limit: u64, too_big: &str) -> Result<String, String> {
    let failed = |error: std::io::Error| format!("cannot read the file: {error}");
    let mut content = Vec::new();
    // Bounded here too: the path could name something endless.
    std::fs::File::open(path)
        .map_err(failed)?
        .take(limit + 1)
        .read_to_end(&mut content)
        .map_err(failed)?;
    if content.len() as u64 > limit {
        return Err(too_big.into());
    }
    String::from_utf8(content).map_err(|_| "the file is not UTF-8 text".into())
}

/// The body for `POST /api/v1/files`: the file's text, under its own name unless given one.
fn upload(path: &str, name: Option<String>) -> Result<Value, String> {
    let content = read_text(path, 1024 * 1024, "the file is over 1 MiB")?;
    let own = std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str());
    let name = name
        .or_else(|| own.map(str::to_owned))
        .ok_or("give the file a name with --name")?;
    Ok(json!({"name": name, "content": content}))
}

/// Removes `--name VALUE` from `args`.
fn take(args: &mut Vec<String>, name: &str) -> Result<Option<String>, String> {
    let Some(at) = args.iter().position(|arg| arg == name) else {
        return Ok(None);
    };
    if at + 1 >= args.len() {
        return Err(USAGE.into());
    }
    args.remove(at);
    Ok(Some(args.remove(at)))
}

/// Exactly `N` arguments are left and none is an unknown option.
fn positional<const N: usize>(args: Vec<String>) -> Result<[String; N], String> {
    if args.iter().any(|arg| arg.starts_with("--")) {
        return Err(USAGE.into());
    }
    args.try_into().map_err(|_| USAGE.into())
}

fn id(raw: &str) -> Result<&str, String> {
    if valid_id(raw) {
        Ok(raw)
    } else {
        Err("an ID may hold only letters, digits and `_`".into())
    }
}

/// IDs go into the path, so nothing that could change it is allowed.
fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `https://HOST[:PORT]`, or `http://` to a loopback host. The value is never echoed: it
/// could hold a password.
fn base_url(raw: Option<&str>) -> Result<String, String> {
    let bad = || "DEVFLOW_API_URL must be https://HOST[:PORT], or http:// to a loopback host";
    let uri: Uri = raw
        .unwrap_or("http://127.0.0.1:8000")
        .parse()
        .map_err(|_| bad())?;
    let authority = uri.authority().ok_or_else(bad)?;
    if authority.as_str().contains('@') || !matches!(uri.path(), "" | "/") || uri.query().is_some()
    {
        return Err(bad().into());
    }
    let host = authority
        .host()
        .trim_start_matches('[')
        .trim_end_matches(']');
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    match uri.scheme_str() {
        Some("https") => {}
        Some("http") if loopback => {}
        _ => return Err(bad().into()),
    }
    Ok(format!(
        "{}://{authority}",
        uri.scheme_str().unwrap_or_default()
    ))
}

fn random_key() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system random source failed");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

struct Reply {
    headers: ureq::http::HeaderMap,
    body: Value,
}

struct Api {
    agent: ureq::Agent,
    base: String,
}

impl Api {
    fn new(base: String) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            // A proxy from the environment would see every token.
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        Self { agent, base }
    }

    fn call(
        &self,
        method: &str,
        path: &str,
        token: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Reply, String> {
        let mut response = self.send(method, path, token, headers, body, true)?;
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Ok(Reply {
            headers: response.headers().clone(),
            body: serde_json::from_str(&text).unwrap_or(Value::Null),
        })
    }

    /// Any status but 2xx, redirects included, is an error. Without `bounded`, the
    /// request has no overall deadline, for a stream that stays open.
    fn send(
        &self,
        method: &str,
        path: &str,
        token: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
        bounded: bool,
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base));
        if !token.is_empty() {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let sent = match body {
            Some(body) => self.agent.run(
                request
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(body.to_string())
                    .map_err(|_| "invalid request")?,
            ),
            None => {
                let request = request.body(()).map_err(|_| "invalid request")?;
                if bounded {
                    self.agent.run(request)
                } else {
                    let request = self
                        .agent
                        .configure_request(request)
                        .timeout_global(None)
                        .build();
                    self.agent.run(request)
                }
            }
        };
        let mut response = sent.map_err(|error| format!("request failed: {error}"))?;
        let status = response.status();
        if !status.is_success() {
            let text = response.body_mut().read_to_string().unwrap_or_default();
            let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let error = &body["error"];
            return Err(match (error["code"].as_str(), error["message"].as_str()) {
                (Some(code), Some(message)) => format!(
                    "{code}: {message} (HTTP {}, request {})",
                    status.as_u16(),
                    error["request_id"].as_str().unwrap_or("unknown")
                ),
                _ => format!("unexpected HTTP {}", status.as_u16()),
            });
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_or_loopback_http_is_accepted() {
        for good in [
            "https://api.example.com",
            "https://api.example.com:8443/",
            "http://127.0.0.1:8000",
            "http://localhost:8000",
            "http://[::1]:8000",
        ] {
            assert!(base_url(Some(good)).is_ok(), "{good}");
        }
        assert_eq!(base_url(None).unwrap(), "http://127.0.0.1:8000");
        assert_eq!(
            base_url(Some("http://localhost:1/")).unwrap(),
            "http://localhost:1"
        );
        for bad in [
            "http://example.com",
            "http://127.0.0.1.evil.example",
            "http://localhost@evil.example",
            "https://user:pass@api.example.com",
            "http://10.0.0.1:8000",
            "ftp://127.0.0.1",
            "https://api.example.com/prefix",
            "https://api.example.com/?x=1",
            "127.0.0.1:8000",
            "",
        ] {
            let error = base_url(Some(bad)).unwrap_err();
            assert!(!bad.contains("pass") || !error.contains("pass"), "{bad}");
        }
    }

    #[test]
    fn server_text_cannot_drive_the_terminal() {
        let body = json!({"summary": "a\u{9b}31m\u{202e}b\u{2066}c\u{7f}d é"});
        let out = printable(&format!("{body:#}"));
        assert_eq!(
            out,
            "{\n  \"summary\": \"a\\u009b31m\\u202eb\\u2066c\\u007fd é\"\n}"
        );
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), body);
    }

    #[test]
    fn an_upload_is_bounded_utf8_under_its_file_name() {
        let dir = std::env::temp_dir().join(format!("devflow-{}", random_key()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("notes.md");
        let path = path.to_str().unwrap();
        std::fs::write(path, "plum").unwrap();
        assert_eq!(
            upload(path, None).unwrap(),
            json!({"name": "notes.md", "content": "plum"})
        );
        assert_eq!(
            upload(path, Some("docs/a".into())).unwrap()["name"],
            "docs/a"
        );
        std::fs::write(path, [0xff, 0xfe]).unwrap();
        assert!(upload(path, None).unwrap_err().contains("UTF-8"));
        std::fs::write(path, vec![b'x'; 1024 * 1024 + 1]).unwrap();
        assert!(upload(path, None).unwrap_err().contains("1 MiB"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ids_cannot_change_the_path() {
        assert!(valid_id("task_0123456789abcdef0123456789abcdef"));
        assert!(valid_id("appr_0123456789abcdef0123456789abcdef"));
        for bad in [
            "",
            "a/b",
            "a?b",
            "..",
            "a%2Fb",
            "a b",
            "a#b",
            &"x".repeat(65),
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
}
