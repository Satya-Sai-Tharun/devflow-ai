//! `devflow-api erase`: removes a person or a task and keeps the anonymised audit facts
//! (ADR 0006, docs/DATABASE.md section 9.3).
use serde_json::{Map, Value, json};
use sqlx::types::Uuid;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};

#[derive(Debug)]
pub enum Subject {
    /// A username.
    User(String),
    /// A public task ID, `task_…`.
    Task(String),
}

#[derive(Debug)]
pub enum Error {
    NotFound,
    /// The tasks a worker still holds.
    Running(Vec<String>),
    Database(sqlx::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("no such user or task"),
            Self::Running(ids) => write!(f, "cancel or wait for running tasks: {}", ids.join(", ")),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

type Counts = Vec<(String, i64)>;

/// One transaction. Without `apply` it does the same work and rolls it back, so the
/// counts are exact. Returns rows per table.
// ponytail: unbatched; batch it if one user ever reaches the statement timeout.
pub async fn erase(pool: &PgPool, subject: &Subject, apply: bool) -> Result<Counts, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL statement_timeout = '60s'")
        .execute(&mut *tx)
        .await?;
    let mut counts = Vec::new();
    let (kind, public) = match subject {
        Subject::User(name) => ("user", erase_user(&mut tx, name, &mut counts).await?),
        Subject::Task(id) => ("task", erase_chain(&mut tx, id, &mut counts).await?),
    };
    if apply {
        let tally: Map<String, Value> = counts.iter().map(|(k, n)| (k.clone(), json!(n))).collect();
        sqlx::query(
            "INSERT INTO audit_events (actor_type, action, target_type, outcome, payload) \
             VALUES ('system', 'erasure.applied', $1, 'success', $2)",
        )
        .bind(kind)
        .bind(sqlx::types::Json(
            json!({"public_id": public, "counts": tally}),
        ))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(counts)
}

/// Every retry carries the same prompt, so the whole chain goes.
async fn erase_chain(
    conn: &mut PgConnection,
    id: &str,
    counts: &mut Counts,
) -> Result<String, Error> {
    let public = crate::tasks::parse(id, "task_").ok_or(Error::NotFound)?;
    let chain: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE chain AS ( \
             SELECT id, retry_of FROM tasks WHERE public_id = $1 \
             UNION SELECT t.id, t.retry_of FROM tasks t JOIN chain c ON t.retry_of = c.id OR t.id = c.retry_of \
         ) SELECT id FROM chain",
    )
    .bind(public)
    .fetch_all(&mut *conn)
    .await?;
    if chain.is_empty() {
        return Err(Error::NotFound);
    }
    erase_tasks(conn, &chain, counts).await?;
    Ok(id.to_owned())
}

async fn erase_tasks(
    conn: &mut PgConnection,
    ids: &[i64],
    counts: &mut Counts,
) -> Result<(), Error> {
    let states: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT public_id, state FROM tasks WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?;
    let running: Vec<String> = states
        .iter()
        .filter(|(_, state)| state == "running")
        .map(|(id, _)| crate::tasks::public("task_", *id))
        .collect();
    if !running.is_empty() {
        return Err(Error::Running(running));
    }
    // The worker removes their containers; after the delete only these ids are left to go by.
    sqlx::query(
        "INSERT INTO erased_sandboxes (public_id) SELECT public_id FROM tasks WHERE id = ANY($1) \
         ON CONFLICT DO NOTHING",
    )
    .bind(ids)
    .execute(&mut *conn)
    .await?;
    // Checkpoints have no foreign key; the rest would cascade, and is counted first.
    for table in ["checkpoint_writes", "checkpoint_blobs", "checkpoints"] {
        let sql = format!(
            "DELETE FROM {table} WHERE thread_id IN (SELECT public_id::text FROM tasks WHERE id = ANY($1))"
        );
        run(conn, counts, table, sql, ids).await?;
    }
    for table in [
        "task_attempts",
        "task_transitions",
        "task_steps",
        "approvals",
        "task_events",
        "outbox",
        "idempotency_keys",
        "model_calls",
    ] {
        // Table names are the constants above.
        let sql = AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE task_id = ANY($1)"
        ));
        let n: i64 = sqlx::query_scalar(sql)
            .bind(ids)
            .fetch_one(&mut *conn)
            .await?;
        counts.push((table.into(), n));
    }
    run(
        conn,
        counts,
        "tasks",
        "DELETE FROM tasks WHERE id = ANY($1)".into(),
        ids,
    )
    .await
}

/// `sql` is built from constants; `$1` is bound to `ids`.
async fn run(
    conn: &mut PgConnection,
    counts: &mut Counts,
    label: &str,
    sql: String,
    ids: &[i64],
) -> Result<(), Error> {
    let done = sqlx::query(AssertSqlSafe(sql))
        .bind(ids)
        .execute(conn)
        .await?;
    counts.push((label.into(), done.rows_affected() as i64));
    Ok(())
}

async fn erase_user(
    conn: &mut PgConnection,
    name: &str,
    counts: &mut Counts,
) -> Result<String, Error> {
    // First: changing the username locks the row, so no task can be added meanwhile.
    let found: Option<(i64, Uuid)> =
        sqlx::query_as("SELECT id, public_id FROM users WHERE username = $1 FOR UPDATE")
            .bind(name.to_ascii_lowercase())
            .fetch_optional(&mut *conn)
            .await?;
    let (user, public) = found.ok_or(Error::NotFound)?;
    sqlx::query(
        "UPDATE users SET username = 'erased-' || public_id, display_name = 'erased', \
             password_hash = '!', is_active = false, failed_login_count = 0, locked_until = NULL \
         WHERE id = $1",
    )
    .bind(user)
    .execute(&mut *conn)
    .await?;
    let users = [user];

    // Their tasks, and others' retries of them, which carry their prompt.
    let owned: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE mine AS ( \
             SELECT id FROM tasks WHERE owner_id = $1 \
             UNION SELECT t.id FROM tasks t JOIN mine m ON t.retry_of = m.id \
         ) SELECT id FROM mine",
    )
    .bind(user)
    .fetch_all(&mut *conn)
    .await?;
    erase_tasks(conn, &owned, counts).await?;

    // What they typed on other people's tasks.
    run(
        conn,
        counts,
        "approval_reasons",
        "UPDATE approvals SET decision_reason = NULL \
         WHERE decided_by = ANY($1) AND decision_reason IS NOT NULL"
            .into(),
        &users,
    )
    .await?;
    sqlx::query("SET LOCAL devflow.erasure = 'on'")
        .execute(&mut *conn)
        .await?;
    run(
        conn,
        counts,
        "event_reasons",
        "UPDATE task_events SET payload = payload - 'reason' WHERE payload->>'reason' IS NOT NULL \
         AND actor IN (SELECT 'principal_' || replace(public_id::text, '-', '') FROM users WHERE id = ANY($1))"
            .into(),
        &users,
    )
    .await?;
    sqlx::query("SET LOCAL devflow.erasure = 'off'")
        .execute(&mut *conn)
        .await?;

    for table in [
        "sessions",
        "personal_access_tokens",
        "native_codes",
        "idempotency_keys",
    ] {
        let sql = format!("DELETE FROM {table} WHERE user_id = ANY($1)");
        run(conn, counts, table, sql, &users).await?;
    }
    // What they uploaded, in shared workspaces too; the chunks go with each file.
    run(
        conn,
        counts,
        "workspace_files",
        "DELETE FROM workspace_files WHERE uploaded_by = ANY($1)".into(),
        &users,
    )
    .await?;
    // A workspace nobody else uses goes; a shared one keeps the placeholder as owner.
    run(
        conn,
        counts,
        "workspaces",
        "DELETE FROM workspaces w WHERE w.owner_id = ANY($1) \
         AND NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.workspace_id = w.id AND m.user_id <> w.owner_id) \
         AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t.workspace_id = w.id)"
            .into(),
        &users,
    )
    .await?;
    run(
        conn,
        counts,
        "workspaces_renamed",
        "UPDATE workspaces SET name = 'erased' WHERE owner_id = ANY($1)".into(),
        &users,
    )
    .await?;
    run(
        conn,
        counts,
        "workspace_members",
        "DELETE FROM workspace_members WHERE user_id = ANY($1)".into(),
        &users,
    )
    .await?;
    Ok(crate::tasks::public("principal_", public))
}
