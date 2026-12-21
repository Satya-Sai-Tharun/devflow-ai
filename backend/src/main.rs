//! `devflow-api [serve|migrate|create-user NAME|prune [--apply]|erase user|task ID [--apply]|healthcheck]`
use std::error::Error;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use devflow_api::config::Settings;
use devflow_api::listener::{DeadlineListener, WRITE_DEADLINE};
use devflow_api::{auth, db, erasure, http, metrics, retention, web};

#[tokio::main]
async fn main() -> Result<(), String> {
    let settings = Settings::load().map_err(|error| error.to_string())?;
    let logs = tracing_subscriber::fmt().with_max_level(settings.log_level);
    if settings.json_logs {
        logs.json().init();
    } else {
        logs.init();
    }

    if let Err(error) = run(settings).await {
        tracing::error!(%error, "command failed");
        std::process::exit(1);
    }
    Ok(())
}

async fn run(settings: Settings) -> Result<(), Box<dyn Error>> {
    match std::env::args().nth(1).as_deref() {
        None | Some("serve") => serve(settings).await,
        Some("migrate") => migrate(settings).await,
        Some("create-user") => create_user(settings).await,
        Some("prune") => prune(settings).await,
        Some("erase") => erase(settings).await,
        Some("healthcheck") => healthcheck(settings.api_port),
        Some(_) => Err(
            "usage: devflow-api [serve|migrate|create-user NAME|prune [--apply]|erase user|task ID [--apply]|healthcheck]"
                .into(),
        ),
    }
}

/// Applies the migrations, then gives the limited roles the passwords from the environment.
async fn migrate(settings: Settings) -> Result<(), Box<dyn Error>> {
    let pool = db::pool(&settings.database_url)?;
    db::MIGRATOR.run(&pool).await?;
    let password = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
    let api = password("DEVFLOW_API_DB_PASSWORD");
    let worker = password("DEVFLOW_WORKER_DB_PASSWORD");
    db::enable_logins(&pool, api.as_deref(), worker.as_deref()).await?;
    Ok(())
}

/// The password is read from stdin so it never appears in the process list.
async fn create_user(settings: Settings) -> Result<(), Box<dyn Error>> {
    let name = std::env::args()
        .nth(2)
        .ok_or("usage: devflow-api create-user NAME")?;
    eprintln!("Password, then Enter (it is shown as you type; pipe it to avoid that):");
    let mut password = String::new();
    std::io::stdin().read_line(&mut password)?;
    let password = password.trim_end_matches(['\r', '\n']);
    auth::create_user(&db::pool(&settings.database_url)?, &name, password).await?;
    tracing::info!("user created");
    Ok(())
}

/// A dry run unless `--apply`. Nothing runs it on a schedule.
async fn prune(settings: Settings) -> Result<(), Box<dyn Error>> {
    let apply = match std::env::args().nth(2).as_deref() {
        None => false,
        Some("--apply") => true,
        Some(_) => return Err("usage: devflow-api prune [--apply]".into()),
    };
    let windows = retention::Windows::from_lookup(|name| std::env::var(name).ok())?;
    let pool = db::pool(&settings.database_url)?;
    let counts = retention::prune(&pool, &windows, apply, 500).await?;
    let verb = if apply { "pruned" } else { "would prune" };
    for (table, count) in counts {
        println!("{verb} {table}: {count}");
    }
    Ok(())
}

/// A dry run unless `--apply`.
async fn erase(settings: Settings) -> Result<(), Box<dyn Error>> {
    const USAGE: &str = "usage: devflow-api erase user NAME|task ID [--apply]";
    let args: Vec<String> = std::env::args().skip(2).collect();
    let (kind, id, apply) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [kind, id] => (kind, id, false),
        [kind, id, "--apply"] => (kind, id, true),
        _ => return Err(USAGE.into()),
    };
    let subject = match kind {
        "user" => erasure::Subject::User(id.into()),
        "task" => erasure::Subject::Task(id.into()),
        _ => return Err(USAGE.into()),
    };
    let pool = db::pool(&settings.database_url)?;
    let verb = if apply { "erased" } else { "would erase" };
    for (table, count) in erasure::erase(&pool, &subject, apply).await? {
        println!("{verb} {table}: {count}");
    }
    Ok(())
}

async fn serve(settings: Settings) -> Result<(), Box<dyn Error>> {
    let pool = db::pool(&settings.database_url)?;
    let mut app = http::router_with(pool.clone(), settings.limits);
    if let Some(token) = &settings.metrics_token {
        app = app.merge(metrics::router(pool.clone(), token));
    }
    // Before listening: a bad directory must not look like a started server.
    if let Some(dir) = &settings.web_dir {
        app = web::attach(app, dir)?;
    }
    let address = (settings.api_host.as_str(), settings.api_port);
    let listener = tokio::net::TcpListener::bind(address).await?;
    tracing::info!(address = %listener.local_addr()?, "listening");
    let listener = DeadlineListener {
        listener,
        limit: WRITE_DEADLINE,
    };
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    pool.close().await;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = terminate.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

/// Container probe; the runtime image has no curl.
fn healthcheck(port: u16) -> Result<(), Box<dyn Error>> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    if response.starts_with("HTTP/1.1 200") {
        Ok(())
    } else {
        Err("unhealthy".into())
    }
}
