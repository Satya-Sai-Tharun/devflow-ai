//! OpenAI-compatible chat completions, against a local server that replays fixtures.
//! Only `ollama.sse` is a recording; each other fixture says what it was written from.

use devflow_engine::provider::openai::{OpenAi, Quirks};
use devflow_engine::provider::{
    Block, Message, ModelInfo, Provider, ProviderError, Reply, Request, Role, Stop, ToolSpec,
    Usage, http_client,
};
use devflow_engine::secrets::ApiKey;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

mod common;
use common::{http, serve, stream};

const OPENAI: &str = include_str!("fixtures/openai/openai.sse");
const KEY: &str = "sk-marker-4f1c";

fn client(url: Url, key: Option<&str>, quirks: Quirks) -> OpenAi {
    let key = key.map(|k| ApiKey::new(k).unwrap());
    OpenAi::new(http_client(&url), url, key, quirks)
}

fn request(messages: Vec<Message>) -> Request {
    Request {
        model: "m".into(),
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

async fn ask(url: Url, request: &Request) -> (Result<Reply, ProviderError>, String) {
    let mut seen = String::new();
    let reply = client(url, Some(KEY), Quirks::default())
        .complete(request, &mut |text| seen.push_str(text))
        .await;
    (reply, seen)
}

async fn answer(response: String) -> Result<Reply, ProviderError> {
    let (url, _) = serve(response).await;
    ask(url, &request(Vec::new())).await.0
}

/// The head, in lower case, and the JSON body that were sent.
async fn sent(key: Option<&str>, quirks: Quirks, request: &Request) -> (String, Value) {
    let (url, seen) = serve(stream(OPENAI)).await;
    client(url, key, quirks)
        .complete(request, &mut |_| {})
        .await
        .unwrap();
    let raw = seen.lock().unwrap()[0].clone();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head.to_lowercase(), serde_json::from_str(body).unwrap())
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

fn message(role: Role, content: Vec<Block>) -> Message {
    Message { role, content }
}

fn chunk(body: Value) -> String {
    format!("data: {body}\n\n")
}

/// A whole reply made of these `delta`s.
fn reply_of(deltas: &[Value], finish: &str) -> String {
    let mut body: String = deltas
        .iter()
        .map(|delta| chunk(json!({"choices": [{"delta": delta}]})))
        .collect();
    body += &chunk(json!({"choices": [{"delta": {}, "finish_reason": finish}]}));
    stream(&(body + "data: [DONE]\n\n"))
}

#[tokio::test]
async fn text_is_streamed_and_returned() {
    let (url, _) = serve(stream(OPENAI)).await;
    let (reply, seen) = ask(url, &request(Vec::new())).await;
    let reply = reply.unwrap();
    assert_eq!(seen, "Héllo 👋");
    assert_eq!(reply.content[0], text("Héllo 👋"));
    assert_eq!(reply.stop, Stop::ToolUse);
}

#[tokio::test]
async fn tool_arguments_arriving_in_pieces_are_joined() {
    let reply = answer(stream(OPENAI)).await.unwrap();
    assert_eq!(
        reply.content[1..],
        [
            call("call_a", "read_file", json!({"path": "a.rs"})),
            call("call_b", "list_files", json!({"path": "."})),
        ]
    );
}

#[tokio::test]
async fn each_tool_result_is_its_own_message_after_its_call() {
    let messages = vec![
        message(Role::User, vec![text("Fix it.")]),
        message(
            Role::Assistant,
            vec![
                Block::Opaque {
                    provider: "anthropic".into(),
                    value: json!({"type": "thinking"}),
                },
                text("Looking."),
                call("call_a", "read_file", json!({"path": "a.rs"})),
                call("call_b", "read_file", json!({"path": "b.rs"})),
            ],
        ),
        message(
            Role::User,
            vec![
                result("call_a", "fn a() {}", false),
                result("call_b", "no such file", true),
            ],
        ),
    ];
    let (head, body) = sent(Some(KEY), Quirks::default(), &request(messages)).await;
    let expected: Value =
        serde_json::from_str(include_str!("fixtures/openai/request.json")).unwrap();
    assert_eq!(body, expected);
    assert!(
        head.starts_with("post /chat/completions http/1.1"),
        "{head}"
    );
    assert!(head.contains(&format!("authorization: bearer {KEY}")));
}

#[tokio::test]
async fn openai_is_asked_for_max_completion_tokens() {
    let quirks = Quirks {
        max_completion_tokens: true,
    };
    let (_, body) = sent(Some(KEY), quirks, &request(Vec::new())).await;
    assert_eq!(body["max_completion_tokens"], 1000);
    assert!(body.get("max_tokens").is_none());
}

#[tokio::test]
async fn no_key_sends_no_authorization_header() {
    let (head, _) = sent(None, Quirks::default(), &request(Vec::new())).await;
    assert!(!head.contains("authorization"), "{head}");
}

#[tokio::test]
async fn usage_separates_cached_tokens() {
    let reply = answer(stream(OPENAI)).await.unwrap();
    let expected = Usage {
        input: 312,
        output: 89,
        cache_read: 4000,
        cache_write: 0,
        estimated: false,
    };
    assert_eq!(reply.usage, expected);
}

#[tokio::test]
async fn missing_usage_is_estimated_and_marked() {
    let got = answer(reply_of(&[json!({"content": "a".repeat(30)})], "stop"))
        .await
        .unwrap();
    assert!(got.usage.estimated);
    assert_eq!(got.usage.output, 10);
    // The whole request, at 1 token per 3 characters.
    let (_, body) = sent(Some(KEY), Quirks::default(), &request(Vec::new())).await;
    let characters = body.to_string().chars().count() as u64;
    assert_eq!(got.usage.input, characters.div_ceil(3));
}

#[tokio::test]
async fn missing_call_ids_are_made_up() {
    let two = json!({"tool_calls": [
        {"index": 0, "function": {"name": "a", "arguments": ""}},
        {"index": 1, "function": {"name": "b", "arguments": ""}},
    ]});
    let mut ids = Vec::new();
    for _ in 0..2 {
        let reply = answer(reply_of(std::slice::from_ref(&two), "tool_calls"))
            .await
            .unwrap();
        for block in reply.content {
            let Block::ToolUse { id, input, .. } = block else {
                panic!("{block:?}");
            };
            assert_eq!(input, json!({}));
            ids.push(id);
        }
    }
    assert_eq!(ids.len(), 4);
    assert!(ids.iter().all(|id| !id.is_empty()));
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4, "unique, also across replies");
}

/// Gemini refuses a later request without the signature it sent with a call.
#[tokio::test]
async fn signed_blocks_are_returned_unchanged() {
    let (url, seen) = serve(stream(include_str!("fixtures/openai/gemini.sse"))).await;
    let provider = client(url, Some(KEY), Quirks::default());
    let asked = request(Vec::new());
    let reply = provider.complete(&asked, &mut |_| {}).await.unwrap();
    let history = request(vec![message(Role::Assistant, reply.content)]);
    provider.complete(&history, &mut |_| {}).await.unwrap();

    let raw = seen.lock().unwrap()[1].clone();
    let body: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
    let extra = json!({"google": {"thought_signature": "SigA"}});
    assert_eq!(body["messages"][1]["tool_calls"][0]["extra_content"], extra);

    // A server at another address does not get it.
    let (_, other) = sent(Some(KEY), Quirks::default(), &history).await;
    let call = &other["messages"][1]["tool_calls"][0];
    assert_eq!(call["id"], "function-call-1");
    assert!(call.get("extra_content").is_none());
}

/// Tried against one conversation for each server the task names.
#[tokio::test]
async fn each_servers_tool_call_is_understood() {
    for (server, fixture) in [
        ("openai", OPENAI),
        ("gemini", include_str!("fixtures/openai/gemini.sse")),
        ("openrouter", include_str!("fixtures/openai/openrouter.sse")),
        ("ollama", include_str!("fixtures/openai/ollama.sse")),
        ("lm studio", include_str!("fixtures/openai/lmstudio.sse")),
    ] {
        let reply = answer(stream(fixture)).await.unwrap();
        assert_eq!(reply.stop, Stop::ToolUse, "{server}");
        let found = reply.content.iter().any(|block| {
            matches!(block, Block::ToolUse { name, input, id }
                if name == "read_file" && *input == json!({"path": "a.rs"}) && !id.is_empty())
        });
        assert!(found, "{server}: {:?}", reply.content);
    }
}

#[tokio::test]
async fn an_error_inside_the_stream_is_an_error() {
    let start = chunk(json!({"choices": [{"delta": {"content": "Hi"}}]}));
    for (error, expected) in [
        (
            json!({"code": 502, "message": "x"}),
            ProviderError::Unavailable,
        ),
        (json!({"code": 402, "message": "x"}), ProviderError::Credit),
        (
            json!({"code": "rate_limit_exceeded", "message": "x"}),
            ProviderError::RateLimited { retry_after: None },
        ),
        (json!({"type": "server_error"}), ProviderError::Unavailable),
        (json!({"type": "authentication_error"}), ProviderError::Auth),
        (json!({"type": "permission_error"}), ProviderError::Auth),
        (json!({"code": "invalid_api_key"}), ProviderError::Auth),
        (
            json!({"code": 500, "message": "no valid API key pool"}),
            ProviderError::Unavailable,
        ),
    ] {
        let failed = chunk(json!({"error": error, "choices": [{"finish_reason": "error"}]}));
        let body = format!("{start}{failed}");
        assert_eq!(answer(stream(&body)).await, Err(expected), "{error}");
    }
}

#[tokio::test]
async fn a_stream_without_its_end_is_unavailable() {
    for marker in [
        "data: [DONE]",
        r#"data: {"choices":[{"index":0,"delta":{},"#,
    ] {
        let cut = &OPENAI[..OPENAI.find(marker).unwrap()];
        let got = answer(stream(cut)).await;
        assert_eq!(got, Err(ProviderError::Unavailable), "{marker}");
    }
    // `[DONE]` without a reason to have stopped.
    let got = answer(stream("data: [DONE]\n\n")).await;
    assert_eq!(got, Err(ProviderError::BadReply));
}

#[tokio::test]
async fn each_status_maps_to_its_error() {
    use ProviderError::*;
    let error = |code: &str, message: &str| {
        json!({"error": {"code": code, "message": message}}).to_string()
    };
    let rejected = |message: &str| Rejected {
        message: message.into(),
    };
    let limited = |retry_after| RateLimited { retry_after };
    let cases = [
        ("400 Bad Request", "", error("x", "bad"), rejected("bad")),
        (
            "400 Bad Request",
            "",
            error("context_length_exceeded", "long"),
            TooLarge,
        ),
        (
            "400 Bad Request",
            "",
            error("x", "This model's maximum context length is 8 tokens."),
            TooLarge,
        ),
        ("401 Unauthorized", "", error("x", "no"), Auth),
        (
            "400 Bad Request",
            "",
            r#"[{"error":{"code":400,"message":"Please pass a valid API key"}}]"#.into(),
            Auth,
        ),
        ("402 Payment Required", "", error("x", "no"), Credit),
        ("403 Forbidden", "", error("x", "no"), Auth),
        (
            "404 Not Found",
            "",
            r#"{"error":"no model"}"#.into(),
            rejected("no model"),
        ),
        (
            "400 Bad Request",
            "",
            r#"[{"error":{"message":"listed"}}]"#.into(),
            rejected("listed"),
        ),
        ("413 Payload Too Large", "", error("x", "big"), TooLarge),
        ("429 Too Many Requests", "", error("x", "x"), limited(None)),
        (
            "429 Too Many Requests",
            "retry-after: 7\r\n",
            error("x", "x"),
            limited(Some(std::time::Duration::from_secs(7))),
        ),
        (
            "429 Too Many Requests",
            "",
            error("insufficient_quota", "x"),
            Credit,
        ),
        (
            "503 Service Unavailable",
            "",
            "<html>no</html>".into(),
            Unavailable,
        ),
        // Only Gemini's 400 and a bare stream error mean the key by their words alone.
        (
            "429 Too Many Requests",
            "",
            error("x", "API key not valid for this rate"),
            limited(None),
        ),
    ];
    for (status, headers, body, expected) in cases {
        let got = answer(http(status, headers, &body)).await;
        assert_eq!(got, Err(expected), "{status} {body}");
    }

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
    let split = format!("bad {}\u{1}{}", &KEY[..4], &KEY[4..]);
    let body = json!({"error": {"message": split}});
    let got = answer(http("400 Bad Request", "", &body.to_string())).await;
    let message = "bad [key]".into();
    assert_eq!(got, Err(ProviderError::Rejected { message }));

    // Without a key there is nothing to take out.
    let (url, _) = serve(http("400 Bad Request", "", r#"{"error":"no"}"#)).await;
    let got = client(url, None, Quirks::default())
        .complete(&request(Vec::new()), &mut |_| {})
        .await;
    let message = "no".into();
    assert_eq!(got, Err(ProviderError::Rejected { message }));
}

#[tokio::test]
async fn broken_tool_input_is_a_bad_reply() {
    for bad in ["{\"path\":", "[1]"] {
        let calls =
            json!({"tool_calls": [{"index": 0, "function": {"name": "a", "arguments": bad}}]});
        let got = answer(reply_of(std::slice::from_ref(&calls), "tool_calls")).await;
        assert_eq!(got, Err(ProviderError::BadReply), "{bad}");
        // Cut off by the limit, it is left out.
        let reply = answer(reply_of(&[calls], "length")).await.unwrap();
        assert_eq!((reply.stop, reply.content), (Stop::MaxTokens, Vec::new()));
    }
}

#[tokio::test]
async fn too_many_calls_are_refused() {
    let calls: Vec<Value> = (0..1001)
        .map(|i| json!({"index": i, "function": {"name": "a"}}))
        .collect();
    let got = answer(reply_of(&[json!({ "tool_calls": calls })], "tool_calls")).await;
    assert_eq!(got, Err(ProviderError::BadReply));
}

#[tokio::test]
async fn models_are_listed() {
    let list = json!({"data": [{"id": "a", "context_length": 8000}, {"id": "b"}]});
    let (url, seen) = serve(http("200 OK", "", &list.to_string())).await;
    let model = |id: &str, context_window| ModelInfo {
        id: id.into(),
        name: id.into(),
        context_window,
    };
    assert_eq!(
        client(url, None, Quirks::default()).models().await,
        Ok(vec![model("a", Some(8000)), model("b", None)])
    );
    assert!(seen.lock().unwrap()[0].starts_with("GET /models "));
}

/// Some compatible servers have no list: the user then types a model's name.
#[tokio::test]
async fn a_server_without_a_model_list_still_works() {
    let (url, _) = serve(http("404 Not Found", "", "<html>no</html>")).await;
    assert_eq!(
        client(url, None, Quirks::default()).models().await,
        Ok(Vec::new())
    );
}
