//! Opening the database (docs/DATABASE.md). The tests that need the pool are in `store/mod.rs`.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use devflow_engine::error::ErrorCode;
use devflow_engine::paths::DataDir;
use devflow_engine::store::{Store, new_id, now_ms};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{AssertSqlSafe, Connection};

fn data_dir() -> (tempfile::TempDir, DataDir) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = DataDir::at(tmp.path().join("data")).unwrap();
    (tmp, dir)
}

/// A connection that is not the store's, as another program would have.
async fn raw(file: &Path) -> SqliteConnection {
    let options = SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(true);
    SqliteConnection::connect_with(&options).await.unwrap()
}

async fn run(db: &mut SqliteConnection, sql: &str) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(db)
        .await
        .map(drop)
}

async fn number(db: &mut SqliteConnection, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
}

fn backup_names(dir: &DataDir) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir.backups())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn opening_creates_the_schema() {
    let (_tmp, dir) = data_dir();
    for folder in [dir.worktrees(), dir.logs(), dir.backups()] {
        assert!(folder.is_dir(), "{folder:?}");
    }
    Store::open(&dir).await.unwrap().close().await;

    let mut db = raw(&dir.database()).await;
    let tables = number(
        &mut db,
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' \
         AND name <> '_sqlx_migrations' AND name NOT LIKE 'sqlite_%'",
    )
    .await;
    assert_eq!(tables, 13);
    // A new database has nothing to back up.
    assert_eq!(backup_names(&dir), [""; 0]);
}

#[cfg(unix)]
#[test]
fn folders_are_readable_by_their_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let (_tmp, dir) = data_dir();
    let root = dir.database().parent().unwrap().to_owned();
    for folder in [root, dir.worktrees(), dir.logs(), dir.backups()] {
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{folder:?}");
    }
}

#[tokio::test]
async fn a_newer_database_is_refused_and_unchanged() {
    let (_tmp, dir) = data_dir();
    Store::open(&dir).await.unwrap().close().await;
    let mut db = raw(&dir.database()).await;
    run(
        &mut db,
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (9999, 'from a newer app', 1, x'00', 0)",
    )
    .await
    .unwrap();
    db.close().await.unwrap();
    let before = fs::read(dir.database()).unwrap();

    let error = Store::open(&dir).await.err().unwrap();

    assert_eq!(error.code, ErrorCode::DatabaseNewer);
    assert_eq!(fs::read(dir.database()).unwrap(), before);
    assert_eq!(backup_names(&dir), [""; 0]);
}

#[tokio::test]
async fn a_pending_migration_makes_a_backup_first() {
    let (_tmp, dir) = data_dir();
    // A database at version 0 that already holds data: migration 0001 is pending.
    let mut db = raw(&dir.database()).await;
    run(
        &mut db,
        "CREATE TABLE marker (x); INSERT INTO marker VALUES (7)",
    )
    .await
    .unwrap();
    db.close().await.unwrap();
    // Three older copies, and a file that is not a backup.
    for (name, age) in [(1, 300), (2, 200), (3, 100)] {
        let file = fs::File::create(dir.backups().join(format!("devflow-{name}.db"))).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age))
            .unwrap();
    }
    fs::write(dir.backups().join("notes.txt"), "keep me").unwrap();

    Store::open(&dir).await.unwrap().close().await;

    // The newest three stay.
    assert_eq!(
        backup_names(&dir),
        ["devflow-0.db", "devflow-2.db", "devflow-3.db", "notes.txt"]
    );
    let mut copy = raw(&dir.backups().join("devflow-0.db")).await;
    assert_eq!(number(&mut copy, "SELECT x FROM marker").await, 7);
    let tasks = "SELECT count(*) FROM sqlite_master WHERE name = 'tasks'";
    assert_eq!(number(&mut copy, tasks).await, 0, "copied after migrating");
}

#[tokio::test]
async fn a_damaged_file_gives_an_error_and_is_kept() {
    let (_tmp, dir) = data_dir();
    let garbage = b"this is not a database".repeat(100);
    fs::write(dir.database(), &garbage).unwrap();

    let error = Store::open(&dir).await.err().unwrap();

    assert_eq!(error.code, ErrorCode::Internal);
    assert_eq!(fs::read(dir.database()).unwrap(), garbage);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_opens_of_a_new_file_at_once_both_succeed() {
    for _ in 0..10 {
        let (_tmp, dir) = data_dir();
        let other = dir.clone();
        let first = tokio::spawn(async move { Store::open(&other).await.map(drop) });
        Store::open(&dir).await.unwrap();
        first.await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn the_schema_refuses_impossible_rows() {
    let (_tmp, dir) = data_dir();
    Store::open(&dir).await.unwrap().close().await;
    let mut db = raw(&dir.database()).await;
    run(
        &mut db,
        "INSERT INTO projects (id, name, path, created_at, last_opened_at)
             VALUES ('p', 'p', '/p', 0, 0);
         INSERT INTO tasks (id, project_id, title, prompt, model, token_limit,
                            created_at, updated_at)
             VALUES ('t', 'p', 't', 't', 'm', 1, 0, 0);
         INSERT INTO task_events VALUES ('t', 1, 0, 'created', 'user', '{}');
         INSERT INTO messages VALUES ('t', 1, 'assistant', '[]', 0, 0, NULL);
         INSERT INTO tool_calls (id, task_id, message_seq, call_id, tool, args)
             VALUES ('c1', 't', 1, 'a', 'run', '{}'), ('c2', 't', 1, 'b', 'run', '{}');
         INSERT INTO approvals (id, task_id, tool_call_id, action, detail,
                                requested_at, expires_at)
             VALUES ('a1', 't', 'c1', 'run', 'ls', 0, 1);",
    )
    .await
    .unwrap();

    let refused = |db_error: Result<(), sqlx::Error>, expected: &str| {
        let message = db_error.expect_err(expected).to_string();
        assert!(message.contains(expected), "{expected}: {message}");
    };

    let wrong_word = "UPDATE tasks SET state = 'paused'";
    refused(run(&mut db, wrong_word).await, "CHECK constraint");
    let passed = "INSERT INTO check_runs (id, task_id, round, position, name, command,
                  status, exit_code) VALUES ('r', 't', 1, 0, 'n', 'c', 'passed', 1)";
    refused(run(&mut db, passed).await, "CHECK constraint");
    let changed = "UPDATE task_events SET kind = 'other'";
    refused(run(&mut db, changed).await, "append-only");
    let second = "INSERT INTO approvals (id, task_id, tool_call_id, action, detail,
                  requested_at, expires_at) VALUES ('a2', 't', 'c2', 'run', 'ls', 0, 1)";
    refused(run(&mut db, second).await, "UNIQUE constraint");

    let decide = "UPDATE approvals SET decision = 'decline', decided_at = 1";
    run(&mut db, decide).await.unwrap();
    refused(run(&mut db, decide).await, "decided once");

    let finish = "UPDATE tasks SET state = 'cancelled',
                  terminal_reason = 'cancelled_by_request', finished_at = 1";
    run(&mut db, finish).await.unwrap();
    let reopen = "UPDATE tasks SET state = 'queued', terminal_reason = NULL, finished_at = NULL";
    refused(run(&mut db, reopen).await, "never reopened");
}

#[test]
fn ids_are_version_7_and_time_is_in_milliseconds() {
    let (first, second) = (new_id(), new_id());
    assert_eq!(first.as_bytes()[14], b'7');
    assert!(first < second, "{first} {second}");
    // After 2020 and before 2100, so it is neither seconds nor microseconds.
    assert!((1_577_836_800_000..4_102_444_800_000).contains(&now_ms()));
}
