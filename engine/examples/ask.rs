//! A check by hand: `ask anthropic "Say hello" [model]`, with `DEVFLOW_API_KEY` set, or
//! `ask openai "Say hello" [model]`, against `DEVFLOW_BASE_URL` (a local Ollama without it).
//! Run it with `cargo run -p devflow-engine --example ask -- ...`.

use std::io::Write;

use devflow_engine::provider::anthropic::Anthropic;
use devflow_engine::provider::openai::{OpenAi, Quirks};
use devflow_engine::provider::{Block, Message, Provider, Request, Role, http_client};
use devflow_engine::secrets::ApiKey;
use devflow_engine::store::providers::check_base_url;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), String> {
    let usage = "usage: ask <anthropic|openai> <prompt> [model]";
    let mut args = std::env::args().skip(1);
    let (Some(kind), Some(prompt)) = (args.next(), args.next()) else {
        return Err(usage.into());
    };
    let (address, model) = match kind.as_str() {
        "anthropic" => ("https://api.anthropic.com".into(), "claude-opus-5-6"),
        "openai" => (
            std::env::var("DEVFLOW_BASE_URL")
                .unwrap_or_else(|_| "http://localhost:11434/v1".into()),
            "qwen3:4b",
        ),
        _ => return Err(usage.into()),
    };
    let url = check_base_url(&address).map_err(|e| e.message)?;
    let key = match std::env::var("DEVFLOW_API_KEY") {
        Ok(key) => Some(ApiKey::new(&key).map_err(|e| e.message)?),
        Err(_) => None,
    };
    let client = http_client(&url);
    let provider: Box<dyn Provider> = if kind == "anthropic" {
        let key = key.ok_or("DEVFLOW_API_KEY is not set")?;
        Box::new(Anthropic::new(client, url, key))
    } else {
        let quirks = Quirks {
            max_completion_tokens: url.host_str() == Some("api.openai.com"),
        };
        Box::new(OpenAi::new(client, url, key, quirks))
    };
    let request = Request {
        model: args.next().unwrap_or_else(|| model.into()),
        system: String::new(),
        messages: vec![Message {
            role: Role::User,
            content: vec![Block::Text { text: prompt }],
        }],
        tools: Vec::new(),
        max_output_tokens: 4096,
    };
    let mut print = |text: &str| {
        print!("{text}");
        let _ = std::io::stdout().flush();
    };
    let reply = provider
        .complete(&request, &mut print)
        .await
        .map_err(|error| format!("{error:?}"))?;
    println!("\n{:?}\n{:?}", reply.stop, reply.usage);
    Ok(())
}
