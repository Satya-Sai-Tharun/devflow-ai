//! Everything the shell does that needs no window: which server and paths it will talk to, the
//! browser sign-in, and the requests. The web view never gets the token.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};
use ureq::http::Uri;

/// `https://HOST[:PORT]`, or `http://` to this computer. The same rule as the CLI's.
pub fn server_address(raw: &str) -> Option<String> {
    let uri: Uri = raw.trim().parse().ok()?;
    let authority = uri.authority()?;
    if authority.as_str().contains('@') || !matches!(uri.path(), "" | "/") || uri.query().is_some()
    {
        return None;
    }
    let host = authority
        .host()
        .trim_start_matches('[')
        .trim_end_matches(']');
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    let scheme = uri.scheme_str()?;
    (scheme == "https" || (scheme == "http" && loopback)).then(|| format!("{scheme}://{authority}"))
}

/// What the web view may ask for: the API's own paths, with nothing that could leave them.
pub fn allowed(method: &str, path: &str) -> bool {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_-".contains(&byte);
    matches!(method, "GET" | "POST" | "DELETE")
        && path.starts_with("/api/v1/")
        && path.bytes().all(|byte| plain(byte) || byte == b'/')
        && query
            .bytes()
            .all(|byte| plain(byte) || b"=&%.:+~".contains(&byte))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn secret() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "The system random source failed.")?;
    Ok(hex(&bytes))
}

pub fn digest(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

fn callback_code(request_line: &str, state: &str) -> Option<String> {
    let target = request_line
        .strip_prefix("GET /callback?")?
        .split(' ')
        .next()?;
    let value = |name: &str| {
        target
            .split('&')
            .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
    };
    let code = value("code")?;
    let hexed = code.len() == 64 && code.bytes().all(|byte| byte.is_ascii_hexdigit());
    (hexed && value("state") == Some(state)).then(|| code.to_owned())
}

/// Waits for the browser to come back with the code. Anything else gets a 404 and is ignored.
pub fn wait_for_code(listener: TcpListener, state: &str, patience: Duration) -> Option<String> {
    listener.set_nonblocking(true).ok()?;
    let until = Instant::now() + patience;
    while Instant::now() < until {
        let Ok((mut stream, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        // Read the whole request: closing with unread input can reset the reply away.
        let mut request = Vec::new();
        let mut chunk = [0; 1024];
        while request.len() < 8192 && !request.windows(4).any(|end| end == b"\r\n\r\n") {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(length) => request.extend_from_slice(&chunk[..length]),
            }
        }
        let text = String::from_utf8_lossy(&request);
        let code = callback_code(text.lines().next().unwrap_or_default(), state);
        let (status, body) = match code {
            Some(_) => (
                "200 OK",
                "Signed in. You can close this tab and return to DevFlow.",
            ),
            None => ("404 Not Found", "Not found."),
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        if code.is_some() {
            return code;
        }
    }
    None
}

fn agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        // A proxy from the environment would see every token.
        .proxy(None)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(timeout)
        .build()
        .into()
}

pub struct Reply {
    pub status: u16,
    pub body: Value,
    pub retry_after: Option<String>,
}

const UNREACHABLE: &str = "Can't reach the server.";

pub fn call(
    base: &str,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&Value>,
    idempotency_key: Option<&str>,
) -> Result<Reply, String> {
    let mut request = ureq::http::Request::builder()
        .method(method)
        .uri(format!("{base}{path}"));
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    if let Some(key) = idempotency_key {
        request = request.header("idempotency-key", key);
    }
    let body = body.map(Value::to_string);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.unwrap_or_default())
        .map_err(|_| "The request is not valid.")?;
    let mut response = agent(Some(Duration::from_secs(30)))
        .run(request)
        .map_err(|_| UNREACHABLE)?;
    let text = response.body_mut().read_to_string().unwrap_or_default();
    Ok(Reply {
        status: response.status().as_u16(),
        retry_after: response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
        body: serde_json::from_str(&text).unwrap_or(Value::Null),
    })
}

/// Opens the event stream. It has no overall deadline: the server ends it.
pub fn stream(base: &str, token: &str, path: &str) -> Option<impl Read + use<>> {
    let response = agent(None)
        .get(format!("{base}{path}"))
        .header("authorization", format!("Bearer {token}"))
        .call()
        .ok()?;
    (response.status() == 200).then(|| response.into_body().into_reader())
}

#[derive(Clone, Default)]
pub struct Frame {
    pub event: String,
    pub id: String,
    pub data: String,
}

/// Splits a `text/event-stream` into events, until it ends or `each` returns false.
pub fn frames(reader: impl Read, mut each: impl FnMut(Frame) -> bool) {
    let mut frame = Frame::default();
    for line in BufReader::new(reader).lines() {
        let Ok(line) = line else { return };
        if line.is_empty() {
            if !frame.data.is_empty() {
                if !each(frame.clone()) {
                    return;
                }
                frame.data.clear();
            }
            frame.event.clear();
            continue;
        }
        let (name, value) = line.split_once(':').unwrap_or((&line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match name {
            "event" => frame.event = value.to_owned(),
            "id" => frame.id = value.to_owned(),
            "data" => {
                if !frame.data.is_empty() {
                    frame.data.push('\n');
                }
                frame.data.push_str(value);
            }
            // A comment is how the server keeps the connection alive; pass the chance to stop.
            "" if frame.data.is_empty() && !each(Frame::default()) => return,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_https_or_loopback_http_is_a_server() {
        for good in [
            "https://devflow.example.com",
            "http://127.0.0.1:8000/",
            "http://[::1]:8000",
            " http://localhost:8000 ",
        ] {
            assert!(server_address(good).is_some(), "{good}");
        }
        assert_eq!(
            server_address("http://localhost:1/").unwrap(),
            "http://localhost:1"
        );
        for bad in [
            "http://example.com",
            "http://127.0.0.1.evil.example",
            "http://localhost@evil.example",
            "https://user:pass@a.example",
            "https://a.example/prefix",
            "https://a.example/?x=1",
            "ftp://127.0.0.1",
            "127.0.0.1:8000",
            "",
        ] {
            assert!(server_address(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_web_view_reaches_only_the_api() {
        for good in [
            "/api/v1/tasks",
            "/api/v1/tasks?limit=20&cursor=a%3D",
            "/api/v1/tasks/task_1/events?last_event_id=3",
        ] {
            assert!(allowed("GET", good), "{good}");
        }
        assert!(allowed("POST", "/api/v1/tasks") && allowed("DELETE", "/api/v1/tokens/token_1"));
        for bad in [
            "/healthz",
            "//evil.example/api/v1/x",
            "/api/v1/../healthz",
            "/api/v1/%2e%2e/x",
            "/api/v1/a b",
            "/api/v1/x#y",
            "https://evil.example/api/v1/tasks",
            "/api/v1/x\r\nHost: evil",
        ] {
            assert!(!allowed("GET", bad), "{bad:?}");
        }
        assert!(!allowed("PUT", "/api/v1/tasks") && !allowed("CONNECT", "/api/v1/tasks"));
    }

    #[test]
    fn the_challenge_is_the_sha256_of_the_verifier() {
        assert_eq!(
            digest("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let (one, two) = (secret().unwrap(), secret().unwrap());
        assert!(one != two && one.len() == 64);
    }

    #[test]
    fn a_callback_needs_the_right_state_and_a_code() {
        let code = "c".repeat(64);
        let line = format!("GET /callback?code={code}&state=s1 HTTP/1.1");
        assert_eq!(callback_code(&line, "s1"), Some(code.clone()));
        assert_eq!(callback_code(&line, "s2"), None);
        for bad in [
            "GET /callback?state=s1 HTTP/1.1",
            "GET /callback?code=zz&state=s1 HTTP/1.1",
            "GET /other?code=c&state=s1 HTTP/1.1",
            "",
        ] {
            assert_eq!(callback_code(bad, "s1"), None, "{bad}");
        }
    }

    fn visit(port: u16, query: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET /callback?{query} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).ok();
        reply
    }

    #[test]
    fn a_stray_request_does_not_end_the_wait() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let waiting =
            thread::spawn(move || wait_for_code(listener, "right", Duration::from_secs(10)));
        let code = "d".repeat(64);
        assert!(visit(port, &format!("code={code}&state=wrong")).starts_with("HTTP/1.1 404"));
        assert!(visit(port, &format!("code={code}&state=right")).starts_with("HTTP/1.1 200"));
        assert_eq!(waiting.join().unwrap(), Some(code));
    }

    #[test]
    fn the_wait_gives_up() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        assert_eq!(
            wait_for_code(listener, "s", Duration::from_millis(100)),
            None
        );
    }

    #[test]
    fn a_redirect_is_not_followed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let served = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut seen = [0; 2048];
            let length = stream.read(&mut seen).unwrap();
            write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
            String::from_utf8_lossy(&seen[..length]).to_lowercase()
        });
        let reply = call(&base, Some("dfp_t"), "GET", "/api/v1/tasks", None, None).unwrap();
        assert_eq!(reply.status, 302);
        assert!(
            served
                .join()
                .unwrap()
                .contains("authorization: bearer dfp_t")
        );
    }

    #[test]
    fn event_stream_blocks_become_frames() {
        let text = ": keep-alive\n\nid: 4\nevent: task.completed\ndata: {\"a\":1}\n\nevent: task.snapshot\ndata: x\ndata: y\n\n";
        let mut seen = Vec::new();
        frames(text.as_bytes(), |frame| {
            seen.push(frame);
            true
        });
        // The comment is passed on as an empty frame, so a quiet stream can still be stopped.
        assert!(seen.remove(0).data.is_empty());
        assert_eq!(seen.len(), 2);
        assert_eq!(
            (
                seen[0].id.as_str(),
                seen[0].event.as_str(),
                seen[0].data.as_str()
            ),
            ("4", "task.completed", "{\"a\":1}")
        );
        // As in a browser, the last id stays until another replaces it.
        assert_eq!((seen[1].id.as_str(), seen[1].data.as_str()), ("4", "x\ny"));
    }
}
