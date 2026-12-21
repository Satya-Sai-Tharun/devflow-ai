//! Runs the built `devflow` binary. The PostgreSQL tests serve the real router on an ephemeral
//! port and need `DATABASE_URL` for a role that may create databases:
//! `cargo test -- --include-ignored`
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use devflow_api::{auth, http};
use serde_json::Value;
use sqlx::PgPool;

const PASSWORD: &str = "correct horse battery";

fn devflow(url: &str, token: Option<&str>, stdin: &str, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_devflow"));
    command
        .args(args)
        .env("DEVFLOW_API_URL", url)
        .env_remove("DEVFLOW_TOKEN")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(token) = token {
        command.env("DEVFLOW_TOKEN", token);
    }
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json(output: &Output) -> Value {
    assert!(output.status.success(), "{}", text(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

fn fails_with(output: &Output, code: &str) {
    assert!(!output.status.success());
    assert!(
        text(&output.stderr).contains(code),
        "{}",
        text(&output.stderr)
    );
}

#[test]
fn a_missing_token_sends_nothing_and_a_dotenv_file_is_ignored() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let dir = std::env::temp_dir().join(format!("devflow-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(".env"),
        format!("DEVFLOW_TOKEN=dfp_{}\n", "0".repeat(64)),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_devflow"))
        .arg("list")
        .current_dir(&dir)
        .env("DEVFLOW_API_URL", &url)
        .env_remove("DEVFLOW_TOKEN")
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    fails_with(&output, "DEVFLOW_TOKEN");
    assert!(listener.accept().is_err(), "a request was sent");
}

#[test]
fn a_redirect_is_not_followed() {
    let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let target = format!("http://{}/api/v1/tasks", elsewhere.local_addr().unwrap());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    // Not joined: a client that never connects must fail the test, not hang it.
    std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut buffer = [0; 4096];
        let _ = stream.read(&mut buffer).unwrap();
        let reply = format!(
            "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(reply.as_bytes()).unwrap();
    });

    let token = format!("dfp_{}", "0".repeat(64));
    let output = devflow(&url, Some(&token), "", &["list"]);

    fails_with(&output, "302");
    assert!(elsewhere.accept().is_err(), "the redirect was followed");
    assert!(!text(&output.stderr).contains(&token));
}

#[test]
fn a_stream_that_drops_before_the_task_ends_fails() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    // Not joined, as above.
    std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut buffer = [0; 4096];
        let _ = stream.read(&mut buffer).unwrap();
        let reply = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
            : keepalive\n\nid: 1\nevent: task.status_changed\ndata: {\"seq\":1}\n\n";
        stream.write_all(reply.as_bytes()).unwrap();
    });

    let token = format!("dfp_{}", "0".repeat(64));
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let id = format!("task_{}", "0".repeat(32));
        let _ = done.send(devflow(&url, Some(&token), "", &["watch", &id]));
    });
    let output = finished
        .recv_timeout(Duration::from_secs(30))
        .expect("watch did not finish within 30 s");

    assert_eq!(text(&output.stdout), "{\"seq\":1}\n");
    fails_with(&output, "stream");
}

#[test]
fn an_insecure_api_url_is_refused() {
    let output = devflow("http://example.com", None, "", &["list"]);
    fails_with(&output, "DEVFLOW_API_URL");
}

/// The command list is `'static`, so a returned ID is leaked for the life of the test.
fn id_of(task: &Value) -> &'static str {
    Box::leak(
        task["task_id"]
            .as_str()
            .unwrap()
            .to_owned()
            .into_boxed_str(),
    )
}

#[sqlx::test(migrator = "devflow_api::db::MIGRATOR")]
#[ignore = "needs PostgreSQL"]
async fn the_cli_drives_the_api(pool: PgPool) {
    auth::create_user(&pool, "alice", PASSWORD).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let db = pool.clone();
    tokio::spawn(async move { axum::serve(listener, http::router(pool)).await });
    // The server runs on this runtime, so the blocking child process waits elsewhere.
    let run = |token: Option<String>, stdin: &'static str, args: Vec<&'static str>| {
        let url = url.clone();
        tokio::task::spawn_blocking(move || devflow(&url, token.as_deref(), stdin, &args))
    };

    let wrong = run(None, "wrong password\n", vec!["login", "alice"]);
    fails_with(&wrong.await.unwrap(), "unauthenticated");

    let login = run(None, "correct horse battery\n", vec!["login", "alice"]);
    let login = login.await.unwrap();
    assert!(login.status.success(), "{}", text(&login.stderr));
    let stdout = text(&login.stdout);
    let token = stdout.trim_end().to_owned();
    assert_eq!(stdout, format!("{token}\n"));
    assert!(token.starts_with("dfp_") && token.len() == 68);
    let stderr = text(&login.stderr);
    assert!(stderr.contains("token_") && stderr.contains("write") && !stderr.contains(&token));
    let mut words = stderr.split_whitespace();
    words.find(|word| *word == "token_id").unwrap();
    let token_id = words.next().unwrap().to_owned();
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE revoked_at IS NULL")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(open, 0, "login left its session open");
    let auth = || Some(token.clone());

    let submitted = json(&run(auth(), "", vec!["submit", "hello"]).await.unwrap());
    assert_eq!(submitted["status"], "queued");
    let task_id = submitted["task_id"].as_str().unwrap().to_owned();
    let first = json(
        &run(auth(), "", vec!["submit", "again", "--key", "k1"])
            .await
            .unwrap(),
    );
    let replay = json(
        &run(auth(), "", vec!["submit", "again", "--key", "k1"])
            .await
            .unwrap(),
    );
    assert_eq!(first["task_id"], replay["task_id"]);
    let reused = run(auth(), "", vec!["submit", "different", "--key", "k1"])
        .await
        .unwrap();
    fails_with(&reused, "conflict_idempotency_key_reuse");
    assert!(text(&reused.stderr).contains("k1"));

    let file = std::env::temp_dir().join(format!("devflow-check-{}.py", std::process::id()));
    std::fs::write(&file, "assert answer\n").unwrap();
    let file: &'static str = Box::leak(file.to_str().unwrap().to_owned().into_boxed_str());
    let checked = json(
        &run(auth(), "", vec!["submit", "with a check", "--check", file])
            .await
            .unwrap(),
    );
    let shown = json(&run(auth(), "", vec!["get", id_of(&checked)]).await.unwrap());
    assert_eq!(shown["check"], "assert answer\n");
    std::fs::remove_file(file).unwrap();
    let gone = run(auth(), "", vec!["submit", "x", "--check", file])
        .await
        .unwrap();
    fails_with(&gone, "cannot read the file");

    // No worker runs here, so the failure is written directly.
    let lost = id_of(&first);
    sqlx::query(
        "UPDATE tasks SET state = 'failed', terminal_reason = 'approval_rejected', \
         finished_at = now() WHERE description = 'again'",
    )
    .execute(&db)
    .await
    .unwrap();
    let retried = json(
        &run(auth(), "", vec!["retry", lost, "--key", "r1"])
            .await
            .unwrap(),
    );
    assert_eq!(retried["status"], "queued");
    assert_eq!(retried["retry_of"], lost);
    let early = run(auth(), "", vec!["retry", id_of(&retried)])
        .await
        .unwrap();
    fails_with(&early, "conflict_invalid_transition");

    // A gate, as the worker would open it.
    let paused = json(&run(auth(), "", vec!["submit", "gated"]).await.unwrap());
    let gate: String = sqlx::query_scalar(
        "WITH t AS (UPDATE tasks SET state = 'needs_approval', started_at = now() \
             WHERE description = 'gated' RETURNING id) \
         INSERT INTO approvals (public_id, task_id, requested_action, requested_scope, \
             requested_by_type, expires_at) \
         SELECT gen_random_uuid(), id, 'Apply patch', '\"tool:repository.write\"', 'worker', \
             now() + interval '1 hour' FROM t \
         RETURNING 'appr_' || replace(public_id::text, '-', '')",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let gate: &'static str = Box::leak(gate.into_boxed_str());
    let approved = json(
        &run(auth(), "", vec!["approve", id_of(&paused), gate])
            .await
            .unwrap(),
    );
    assert_eq!(approved["status"], "running");
    assert_eq!(approved["approval"]["decision"], "approve");

    let listed = json(&run(auth(), "", vec!["list"]).await.unwrap());
    assert!(
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["task_id"] == task_id.as_str())
    );
    let id: &'static str = Box::leak(task_id.clone().into_boxed_str());
    let got = json(&run(auth(), "", vec!["get", id]).await.unwrap());
    assert_eq!(got["task_id"], task_id.as_str());

    let unknown = format!("appr_{}", "0".repeat(32));
    let unknown: &'static str = Box::leak(unknown.into_boxed_str());
    let rejected = run(auth(), "", vec!["reject", id, unknown, "--reason", "no"]);
    fails_with(&rejected.await.unwrap(), "conflict_approval_not_pending");

    let cancelled = json(
        &run(auth(), "", vec!["cancel", id, "--reason", "stop"])
            .await
            .unwrap(),
    );
    assert_eq!(cancelled["cancellation"]["requested"], true);

    // The task is cancelled now, so the server replays its events and closes.
    let watch = run(auth(), "", vec!["watch", id]);
    let watched = tokio::time::timeout(Duration::from_secs(30), watch)
        .await
        .expect("watch did not finish within 30 s")
        .unwrap();
    assert!(watched.status.success(), "{}", text(&watched.stderr));
    let lines: Vec<Value> = text(&watched.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["event"], "task.snapshot");
    assert_eq!(lines[0]["status"], "cancelled");
    let seqs: Vec<i64> = lines[1..]
        .iter()
        .map(|e| e["seq"].as_i64().unwrap())
        .collect();
    assert_eq!(seqs, [1, 2, 3, 4]);
    assert_eq!(lines[4]["event"], "task.cancelled");

    // Once retention has taken its events, the terminal snapshot alone ends the watch.
    sqlx::query("UPDATE tasks SET finished_at = now() - interval '100 days' WHERE is_terminal")
        .execute(&db)
        .await
        .unwrap();
    let windows = devflow_api::retention::Windows::default();
    devflow_api::retention::prune(&db, &windows, true, 100)
        .await
        .unwrap();
    let watch = run(auth(), "", vec!["watch", id]);
    let watched = tokio::time::timeout(Duration::from_secs(30), watch)
        .await
        .expect("watch did not finish within 30 s")
        .unwrap();
    assert!(watched.status.success(), "{}", text(&watched.stderr));
    assert_eq!(text(&watched.stdout).lines().count(), 1);
    let nobody = format!("task_{}", "0".repeat(32));
    let nobody: &'static str = Box::leak(nobody.into_boxed_str());
    let missing = run(auth(), "", vec!["watch", nobody]);
    fails_with(&missing.await.unwrap(), "not_found");

    let token_id: &'static str = Box::leak(token_id.into_boxed_str());
    let revoked = run(auth(), "", vec!["revoke", token_id]).await.unwrap();
    assert!(revoked.status.success(), "{}", text(&revoked.stderr));
    fails_with(
        &run(auth(), "", vec!["list"]).await.unwrap(),
        "unauthenticated",
    );
}

#[test]
fn watch_reconnects_from_the_last_event_when_the_server_expires_the_stream() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    let (seen, requests) = std::sync::mpsc::channel();
    // Not joined, as above.
    std::thread::spawn(move || {
        for events in [
            "id: 1\nevent: task.status_changed\ndata: {\"seq\":1}\n\n\
             event: task.stream_error\ndata: {\"code\":\"stream_expired\"}\n\n",
            "id: 2\nevent: task.completed\ndata: {\"seq\":2}\n\n",
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let mut buffer = [0; 4096];
            let read = stream.read(&mut buffer).unwrap();
            seen.send(text(&buffer[..read]).to_lowercase()).unwrap();
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            stream
                .write_all(format!("{head}{events}").as_bytes())
                .unwrap();
        }
    });

    let token = format!("dfp_{}", "0".repeat(64));
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let id = format!("task_{}", "0".repeat(32));
        let _ = done.send(devflow(&url, Some(&token), "", &["watch", &id]));
    });
    let output = finished
        .recv_timeout(Duration::from_secs(30))
        .expect("watch did not finish within 30 s");

    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(!requests.recv().unwrap().contains("last-event-id"));
    assert!(requests.recv().unwrap().contains("last-event-id: 1\r\n"));
}
