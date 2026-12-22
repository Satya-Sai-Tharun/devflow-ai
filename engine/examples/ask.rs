//! A check by hand with a real key:
//! `cargo run -p devflow-engine --example ask -- anthropic "Say hello" [model]`

use std::io::Write;

use devflow_engine::provider::anthropic::Anthropic;
use devflow_engine::provider::{Block, Message, Provider, Request, Role, http_client};
use devflow_engine::secrets::ApiKey;
use url::Url;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (Some("anthropic"), Some(prompt)) = (args.next().as_deref(), args.next()) else {
        return Err("usage: ask anthropic <prompt> [model]".into());
    };
    let key = std::env::var("DEVFLOW_API_KEY").map_err(|_| "DEVFLOW_API_KEY is not set")?;
    let url = Url::parse("https://api.anthropic.com").map_err(|e| e.to_string())?;
    let provider = Anthropic::new(
        http_client(&url),
        url,
        ApiKey::new(&key).map_err(|e| e.message)?,
    );
    let request = Request {
        model: args.next().unwrap_or_else(|| "claude-opus-5-6".into()),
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
