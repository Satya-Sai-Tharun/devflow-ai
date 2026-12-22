//! The Anthropic protocol, against a local server that replays fixtures.

use std::sync::{Arc, Mutex};

use devflow_engine::provider::anthropic::Anthropic;
use devflow_engine::provider::{
    Block, Message, ModelInfo, Provider, ProviderError, Reply, Request, Role, Stop, ToolSpec,
    Usage, http_client,
};
use devflow_engine::secrets::ApiKey;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

const TOOLS: &str = include_str!("fixtures/anthropic/tools.sse");
const KEY: &str = "sk-marker-4f1c";

/// Answers every connection with `response`, and keeps what was sent to it.
async fn serve(response: String) -> (Url, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let n = stream.read(&mut buffer).await.unwrap();
                got.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&got);
                if n == 0 || whole(&text) {
                    log.lock().unwrap().push(text.into_owned());
                    break;
                }
            }
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    (Url::parse(&url).unwrap(), seen)
}

fn whole(request: &str) -> bool {
    let Some((head, body)) = request.split_once("\r\n\r\n") else {
        return false;
    };
    let length = head
        .lines()
        .find_map(|line| {
            line.to_lowercase()
                .strip_prefix("content-length:")?
                .trim()
                .parse()
                .ok()
        })
        .unwrap_or(0);
    body.len() >= length
}

fn http(status: &str, headers: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nconnection: close\r\n{headers}\r\n{body}")
}

fn stream(body: &str) -> String {
    http("200 OK", "content-type: text/event-stream\r\n", body)
}

fn request(messages: Vec<Message>) -> Request {
    Request {
        model: "claude-test".into(),
        system: "Be careful.".into(),
        messages,
        tools: vec![ToolSpec {
            name: "read_file".into(),
            description: "Reads a file.".into(),
            input_schema: json!({"type": "object"}),
        }],
        max_output_tokens: 1000,
    }
}

fn client(url: Url) -> Anthropic {
    Anthropic::new(http_client(&url), url, ApiKey::new(KEY).unwrap())
}

async fn ask(url: Url, request: &Request) -> (Result<Reply, ProviderError>, Vec<String>) {
    let mut seen = Vec::new();
    let reply = client(url)
        .complete(request, &mut |text| seen.push(text.to_owned()))
        .await;
    (reply, seen)
}

async fn answer(response: String) -> Result<Reply, ProviderError> {
    let (url, _) = serve(response).await;
    ask(url, &request(Vec::new())).await.0
}

/// The JSON body that was sent.
async fn sent(messages: Vec<Message>) -> (String, Value) {
    let (url, seen) = serve(stream(TOOLS)).await;
    ask(url, &request(messages)).await.0.unwrap();
    let raw = seen.lock().unwrap()[0].clone();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head.to_lowercase(), serde_json::from_str(body).unwrap())
}

fn opaque(provider: &str, value: Value) -> Block {
    Block::Opaque {
        provider: provider.into(),
        value,
    }
}

fn text(text: &str) -> Block {
    Block::Text { text: text.into() }
}

fn call(id: &str, name: &str, input: Value) -> Block {
    Block::ToolUse {
        id: id.into(),
        name: name.into(),
        input,
    }
}

fn result(id: &str, output: &str, is_error: bool) -> Block {
    Block::ToolResult {
        id: id.into(),
        output: output.into(),
        is_error,
    }
}

fn conversation() -> Vec<Message> {
    let message = |role, content| Message { role, content };
    vec![
        message(Role::User, vec![text("Fix it.")]),
        message(
            Role::Assistant,
            vec![
                opaque(
                    "anthropic",
                    json!({"type": "thinking", "thinking": "Look first.", "signature": "EqQBsig=="}),
                ),
                opaque("openai", json!({"type": "reasoning"})),
                call("toolu_1", "read_file", json!({"path": "a.rs"})),
                call("toolu_2", "read_file", json!({"path": "b.rs"})),
            ],
        ),
        message(
            Role::User,
            vec![
                result("toolu_1", "fn a() {}", false),
                result("toolu_2", "no such file", true),
            ],
        ),
    ]
}

#[tokio::test]
async fn text_is_streamed_and_returned() {
    let (url, _) = serve(stream(TOOLS)).await;
    let (reply, seen) = ask(url, &request(Vec::new())).await;
    let reply = reply.unwrap();
    assert_eq!(seen, ["Héllo ", "👋"]);
    assert_eq!(reply.content[2], text("Héllo 👋"));
    assert_eq!(reply.stop, Stop::ToolUse);
}

#[tokio::test]
async fn two_tool_calls_in_one_reply_keep_their_order() {
    let reply = answer(stream(TOOLS)).await.unwrap();
    assert_eq!(
        reply.content[3..],
        [
            call("toolu_1", "read_file", json!({"path": "a.rs"})),
            call("toolu_2", "list_files", json!({})),
        ]
    );
}

#[tokio::test]
async fn the_request_matches_the_documented_format() {
    let (head, body) = sent(conversation()).await;
    let mut expected: Value =
        serde_json::from_str(include_str!("fixtures/anthropic/request.json")).unwrap();
    expected.as_object_mut().unwrap().remove("_source");
    assert_eq!(body, expected);
    assert!(head.starts_with("post /v1/messages http/1.1"), "{head}");
    assert!(head.contains(&format!("x-api-key: {KEY}")));
    assert!(head.contains("anthropic-version: 2026-10-21"));
}

#[tokio::test]
async fn signed_blocks_are_returned_unchanged() {
    let reply = answer(stream(TOOLS)).await.unwrap();
    let thinking = json!({"type": "thinking", "thinking": "Look first.", "signature": "EqQBsig=="});
    let redacted = json!({"type": "redacted_thinking", "data": "EmwKsecret"});
    assert_eq!(
        reply.content[..2],
        [
            opaque("anthropic", thinking.clone()),
            opaque("anthropic", redacted.clone()),
        ]
    );
    let mut content = reply.content;
    content.push(opaque("openai", json!({"type": "reasoning"})));
    let (_, body) = sent(vec![Message {
        role: Role::Assistant,
        content,
    }])
    .await;
    let back = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(back[..2], [thinking, redacted]);
    assert_eq!(back.len(), 5, "the other provider's block is left out");
}

#[tokio::test]
async fn the_unchanged_beginning_is_marked_for_caching() {
    let mark = json!({"type": "ephemeral"});
    let thinking = json!({"type": "thinking", "thinking": "", "signature": "s"});
    let (_, body) = sent(vec![Message {
        role: Role::Assistant,
        content: vec![text("Done."), opaque("anthropic", thinking.clone())],
    }])
    .await;
    assert_eq!(body["system"][0]["cache_control"], mark);
    let content = &body["messages"][0]["content"];
    assert_eq!(content[0]["cache_control"], mark);
    // Thinking cannot be marked.
    assert_eq!(content[1], thinking);

    // Without instructions, the tools are the unchanged beginning.
    let (url, seen) = serve(stream(TOOLS)).await;
    let mut bare = request(Vec::new());
    bare.system.clear();
    ask(url, &bare).await.0.unwrap();
    let raw = seen.lock().unwrap()[0].clone();
    let body: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert!(body.get("system").is_none());
    assert_eq!(body["tools"][0]["cache_control"], mark);
}

#[tokio::test]
async fn usage_separates_cached_tokens() {
    let reply = answer(stream(TOOLS)).await.unwrap();
    let expected = Usage {
        input: 12,
        output: 89,
        cache_read: 4000,
        cache_write: 300,
        estimated: false,
    };
    assert_eq!(reply.usage, expected);
}

/// The fixture up to, not including, the first `marker`.
fn until(marker: &str) -> &'static str {
    &TOOLS[..TOOLS.find(marker).unwrap()]
}

#[tokio::test]
async fn an_error_inside_the_stream_is_an_error() {
    for (kind, expected) in [
        ("overloaded_error", ProviderError::Unavailable),
        ("authentication_error", ProviderError::Auth),
        ("billing_error", ProviderError::Credit),
        (
            "rate_limit_error",
            ProviderError::RateLimited { retry_after: None },
        ),
    ] {
        let body = format!(
            "{}event: error\ndata: {{\"type\":\"error\",\"error\":{{\"type\":\"{kind}\",\"message\":\"x\"}}}}\n\n",
            until("event: message_delta")
        );
        assert_eq!(answer(stream(&body)).await, Err(expected), "{kind}");
    }
}

#[tokio::test]
async fn a_stream_without_its_end_is_unavailable() {
    for marker in ["event: message_stop", "event: content_block_stop"] {
        let got = answer(stream(until(marker))).await;
        assert_eq!(got, Err(ProviderError::Unavailable), "{marker}");
    }
    // The connection closes before the promised length.
    let cut = http("200 OK", "content-length: 100000\r\n", until("event: ping"));
    assert_eq!(answer(cut).await, Err(ProviderError::Unavailable));
}

#[tokio::test]
async fn each_status_maps_to_its_error() {
    use ProviderError::*;
    let error = |kind: &str, message: &str| {
        json!({"type": "error", "error": {"type": kind, "message": message}}).to_string()
    };
    let rejected = |message: &str| Rejected {
        message: message.into(),
    };
    let limited = |retry_after| RateLimited { retry_after };
    let spent = json!({"error": {"type": "rate_limit_error", "message": "x",
        "details": {"error_code": "enforced_spend_limit_reached"}}})
    .to_string();
    let cases = [
        (
            "400 Bad Request",
            "",
            error("invalid_request_error", "bad"),
            rejected("bad"),
        ),
        (
            "400 Bad Request",
            "",
            error("invalid_request_error", "prompt is too long: 9 > 8"),
            TooLarge,
        ),
        (
            "401 Unauthorized",
            "",
            error("authentication_error", "no"),
            Auth,
        ),
        (
            "402 Payment Required",
            "",
            error("billing_error", "no"),
            Credit,
        ),
        ("403 Forbidden", "", error("permission_error", "no"), Auth),
        (
            "404 Not Found",
            "",
            error("not_found_error", "no model"),
            rejected("no model"),
        ),
        (
            "413 Payload Too Large",
            "",
            error("request_too_large", "big"),
            TooLarge,
        ),
        (
            "429 Too Many Requests",
            "",
            error("rate_limit_error", "x"),
            limited(None),
        ),
        (
            "429 Too Many Requests",
            "retry-after: 7\r\n",
            error("rate_limit_error", "x"),
            limited(Some(std::time::Duration::from_secs(7))),
        ),
        ("429 Too Many Requests", "", spent, Credit),
        (
            "500 Internal Server Error",
            "",
            error("api_error", "x"),
            Unavailable,
        ),
        (
            "529 Overloaded",
            "",
            error("overloaded_error", "x"),
            Unavailable,
        ),
        ("502 Bad Gateway", "", "<html>no</html>".into(), Unavailable),
        (
            "400 Bad Request",
            "",
            "<html>no</html>".into(),
            rejected("The server answered with status 400."),
        ),
    ];
    for (status, headers, body, expected) in cases {
        let got = answer(http(status, headers, &body)).await;
        assert_eq!(got, Err(expected), "{status} {body}");
    }

    // A page where the stream should be.
    let page = http("200 OK", "content-type: text/html\r\n", "<html>no</html>");
    assert_eq!(answer(page).await, Err(BadReply));

    let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", free.local_addr().unwrap());
    drop(free);
    let (got, _) = ask(Url::parse(&url).unwrap(), &request(Vec::new())).await;
    assert_eq!(got, Err(Unavailable));
}

#[tokio::test]
async fn an_echoed_key_is_not_repeated() {
    let body = json!({"error": {"type": "invalid_request_error",
        "message": format!("bad {KEY}\u{1b}[0m{}", "x".repeat(900))}});
    let got = answer(http("400 Bad Request", "", &body.to_string())).await;
    let Err(ProviderError::Rejected { message }) = got else {
        panic!("{got:?}");
    };
    assert!(message.starts_with("bad [key][0m"), "{message}");
    assert!(message.chars().count() <= 500);

    // Removing a control character must not put the key back together.
    let split = format!("{}\u{1}{}", &KEY[..4], &KEY[4..]);
    let body = json!({"error": {"message": split}});
    let got = answer(http("400 Bad Request", "", &body.to_string())).await;
    let message = "[key]".into();
    assert_eq!(got, Err(ProviderError::Rejected { message }));
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    let (other, seen) = serve(stream(TOOLS)).await;
    let moved = http(
        "307 Temporary Redirect",
        &format!("location: {other}\r\n"),
        "",
    );
    let got = answer(moved).await;
    assert!(
        matches!(got, Err(ProviderError::Rejected { .. })),
        "{got:?}"
    );
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn broken_tool_input_is_a_bad_reply() {
    for bad in [r#"{\"path\":"#, "[1]"] {
        let body = TOOLS
            .replace(r#" \"a.rs\"}"#, "")
            .replace(r#"{\"path\":"#, bad);
        assert_eq!(
            answer(stream(&body)).await,
            Err(ProviderError::BadReply),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn models_are_listed() {
    let list = json!({"data": [{"id": "claude-a", "display_name": "Claude A",
        "max_input_tokens": 1000000}, {"id": "claude-b"}], "has_more": false});
    let (url, seen) = serve(http("200 OK", "", &list.to_string())).await;
    let model = |id: &str, name: &str, context_window| ModelInfo {
        id: id.into(),
        name: name.into(),
        context_window,
    };
    assert_eq!(
        client(url).models().await,
        Ok(vec![
            model("claude-a", "Claude A", Some(1_000_000)),
            model("claude-b", "claude-b", None),
        ])
    );
    assert!(seen.lock().unwrap()[0].starts_with("GET /v1/models?limit=1000 "));
}

/// A tool call cut off by the token limit is the limit's doing, not a broken reply.
#[tokio::test]
async fn a_cut_off_tool_call_is_left_out() {
    for (reason, stop) in [("max_tokens", Stop::MaxTokens), ("refusal", Stop::Refused)] {
        let cut = TOOLS.replace(r#" \"a.rs\"}"#, "").replace(
            r#""stop_reason":"tool_use""#,
            &format!(r#""stop_reason":"{reason}""#),
        );
        // With and without the end of the block.
        let open = cut.replace(
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":3}",
            "event: ping\ndata: {\"type\":\"ping\"}",
        );
        assert_ne!(cut, open);
        for body in [cut, open] {
            let reply = answer(stream(&body)).await.unwrap();
            assert_eq!(reply.stop, stop);
            assert_eq!(reply.usage.output, 89);
            assert_eq!(
                reply.content.last(),
                Some(&call("toolu_2", "list_files", json!({})))
            );
            assert_eq!(reply.content.len(), 4);
        }
    }
}

#[tokio::test]
async fn too_many_blocks_are_refused() {
    let blocks: String = (0..1001)
        .map(|i| {
            format!(
                "data: {{\"type\":\"content_block_start\",\"index\":{i},\"content_block\":{{\"type\":\"text\",\"text\":\"\"}}}}\n\ndata: {{\"type\":\"content_block_stop\",\"index\":{i}}}\n\n"
            )
        })
        .collect();
    let body = format!(
        "{blocks}{}",
        &TOOLS[TOOLS.find("event: message_delta").unwrap()..]
    );
    assert_eq!(answer(stream(&body)).await, Err(ProviderError::BadReply));
}

/// The API refuses an error result with nothing in it.
#[tokio::test]
async fn a_silent_failure_still_says_something() {
    let (_, body) = sent(vec![Message {
        role: Role::User,
        content: vec![result("a", "", true), result("b", "", false)],
    }])
    .await;
    let content = &body["messages"][0]["content"];
    assert_eq!(content[0]["content"], "(no output)");
    assert_eq!(content[1]["content"], "");
}
