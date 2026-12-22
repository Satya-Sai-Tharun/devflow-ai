//! A check by hand: `ask <preset> "Say hello" <model>`, with `DEVFLOW_API_KEY` set for a
//! hosted provider. `DEVFLOW_BASE_URL` replaces the preset's address.
//! Run it with `cargo run -p devflow-engine --example ask -- ...`.

use std::io::Write;

use devflow_engine::provider::presets::{build, presets};
use devflow_engine::provider::retry::with_retry;
use devflow_engine::provider::{Block, Message, Request, Role};
use devflow_engine::secrets::{ApiKey, Keychain, OneKey};
use devflow_engine::store::providers::Provider;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), String> {
    let ids: Vec<_> = presets().iter().map(|preset| preset.id).collect();
    let usage = format!("usage: ask <{}> <prompt> <model>", ids.join("|"));
    let mut args = std::env::args().skip(1);
    let (Some(id), Some(prompt), Some(model)) = (args.next(), args.next(), args.next()) else {
        return Err(usage);
    };
    let preset = presets().iter().find(|p| p.id == id).ok_or(usage)?;
    let key = std::env::var("DEVFLOW_API_KEY").ok();
    let provider = Provider {
        id: "ask".into(),
        kind: preset.kind,
        name: preset.name.into(),
        base_url: std::env::var("DEVFLOW_BASE_URL").unwrap_or_else(|_| preset.base_url.into()),
        needs_key: preset.needs_key || key.is_some(),
        default_model: None,
        last_checked_at: None,
        last_check_error: None,
        created_at: 0,
    };
    // The key goes there, and `DEVFLOW_BASE_URL` may be left over from another run.
    eprintln!("asking {}", provider.base_url);
    let provider = match key {
        Some(key) => build(
            &provider,
            &OneKey::new(ApiKey::new(&key).map_err(|e| e.message)?),
        ),
        None => build(&provider, &Keychain),
    }
    .map_err(|e| e.message)?;
    let request = Request {
        model,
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
    let mut restart = || println!("\n[trying again]");
    let reply = with_retry(provider.as_ref(), &request, &mut print, &mut restart)
        .await
        .map_err(|error| error.to_string())?;
    println!("\n{:?}\n{:?}", reply.stop, reply.usage);
    Ok(())
}
