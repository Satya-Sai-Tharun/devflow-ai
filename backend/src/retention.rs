//! `devflow-api prune`: deletes what has outlived its window (docs/DATABASE.md section 9).
//! Only terminal tasks age; an unfinished task has no `finished_at`, so nothing of it matches.
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, PgPool};

/// Days to keep, from the end of each thing (ADR 0006). There is no window for attempts:
/// they go only with their task, which the task and its history still reference.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Windows {
    pub outbox_delivered: i32,
    pub outbox_dead_letter: i32,
    /// Checkpoints and step outputs.
    pub outputs: i32,
    pub events: i32,
    pub steps: i32,
    /// Tasks with their attempts, transitions, approvals and anything else left of them.
    pub tasks: i32,
    pub audit: i32,
    /// Sessions and access tokens, counted from when they expired or were revoked.
    pub credentials: i32,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            outbox_delivered: 7,
            outbox_dead_letter: 90,
            outputs: 30,
            events: 90,
            steps: 180,
            tasks: 365,
            audit: 730,
            credentials: 30,
        }
    }
}

impl Windows {
    /// Errors name the variable, never its value.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut windows = Self::default();
        for (name, field) in [
            (
                "DEVFLOW_RETAIN_OUTBOX_DELIVERED_DAYS",
                &mut windows.outbox_delivered,
            ),
            (
                "DEVFLOW_RETAIN_OUTBOX_DEAD_LETTER_DAYS",
                &mut windows.outbox_dead_letter,
            ),
            ("DEVFLOW_RETAIN_OUTPUTS_DAYS", &mut windows.outputs),
            ("DEVFLOW_RETAIN_EVENTS_DAYS", &mut windows.events),
            ("DEVFLOW_RETAIN_STEPS_DAYS", &mut windows.steps),
            ("DEVFLOW_RETAIN_TASKS_DAYS", &mut windows.tasks),
            ("DEVFLOW_RETAIN_AUDIT_DAYS", &mut windows.audit),
            ("DEVFLOW_RETAIN_CREDENTIALS_DAYS", &mut windows.credentials),
        ] {
            if let Some(value) = lookup(name) {
                *field = value
                    .parse()
                    .ok()
                    .filter(|days| (1..=36_500).contains(days))
                    .ok_or(format!(
                        "{name}: must be a whole number of days, 1 to 36500"
                    ))?;
            }
        }
        // Checkpoints have no foreign key: a task deleted first would orphan them.
        if windows.outputs > windows.tasks {
            return Err(
                "DEVFLOW_RETAIN_OUTPUTS_DAYS: must not exceed DEVFLOW_RETAIN_TASKS_DAYS".into(),
            );
        }
        Ok(windows)
    }
}

/// Candidate IDs, oldest key first: `$1` days, `$2` after this ID, `$3` batch size.
const TASKS: &str = "SELECT id FROM tasks WHERE finished_at < now() - make_interval(days => $1) \
     AND id > $2 ORDER BY id LIMIT $3";
const AUDIT: &str = "SELECT id FROM audit_events WHERE occurred_at < now() - make_interval(days => $1) \
     AND id > $2 ORDER BY id LIMIT $3";
// Only for terminal tasks: a dead letter may explain why an unfinished task is stuck.
const OUTBOX: &str = "SELECT x.id FROM outbox x JOIN tasks t ON t.id = x.task_id \
     WHERE x.status = $4 AND CASE x.status WHEN 'delivered' THEN x.delivered_at ELSE x.dead_lettered_at END < now() - make_interval(days => $1) \
     AND t.finished_at IS NOT NULL AND x.id > $2 ORDER BY x.id LIMIT $3";
const THREADS: &str = "thread_id IN (SELECT public_id::text FROM tasks WHERE id = ANY($1))";
const OF_TASKS: &str = "task_id = ANY($1)";

enum Act {
    Delete,
    /// Keeps the step row: that it ran, how long, and how it ended (section 9.5).
    ClearOutputs,
    /// Keeps the task, drops the model's answer and the check's output (ADR 0006).
    ClearAnswer,
    /// Keeps the decision, drops the content that was shown for it (ADR 0006).
    ClearDetail,
    /// Rows the task delete takes with it by cascade.
    Count,
}

/// Prunes in the order that keeps references valid, each batch in its own short
/// transaction. A dry run counts each step against the current rows and changes nothing,
/// so its task step also counts rows an earlier step would take. With `apply` it writes
/// one content-free audit row with the counts. Returns `step.table` counts.
pub async fn prune(
    pool: &PgPool,
    windows: &Windows,
    apply: bool,
    batch: i64,
) -> Result<Vec<(String, i64)>, sqlx::Error> {
    use Act::*;
    let task_rows = [
        "task_attempts",
        "task_transitions",
        "task_steps",
        "approvals",
        "task_events",
        "outbox",
        "idempotency_keys",
        "model_calls",
    ]
    .map(|table| (table, OF_TASKS, Count));
    let steps = [
        (
            "outbox_delivered",
            windows.outbox_delivered,
            OUTBOX,
            Some("delivered"),
            vec![("outbox", "id = ANY($1)", Delete)],
        ),
        (
            "outbox_dead_letter",
            windows.outbox_dead_letter,
            OUTBOX,
            Some("dead_letter"),
            vec![("outbox", "id = ANY($1)", Delete)],
        ),
        (
            "outputs",
            windows.outputs,
            TASKS,
            None,
            vec![
                ("checkpoint_writes", THREADS, Delete),
                ("checkpoint_blobs", THREADS, Delete),
                ("checkpoints", THREADS, Delete),
                (
                    "task_steps",
                    "task_id = ANY($1) AND (outputs_ref IS NOT NULL OR outputs_summary IS NOT NULL)",
                    ClearOutputs,
                ),
                (
                    "tasks",
                    "id = ANY($1) AND (answer IS NOT NULL OR check_output IS NOT NULL)",
                    ClearAnswer,
                ),
                (
                    "approvals",
                    "task_id = ANY($1) AND detail IS NOT NULL",
                    ClearDetail,
                ),
            ],
        ),
        // One batch holds every event of its tasks: a partial gap would replay silently.
        (
            "events",
            windows.events,
            TASKS,
            None,
            vec![("task_events", OF_TASKS, Delete)],
        ),
        (
            "steps",
            windows.steps,
            TASKS,
            None,
            vec![
                ("task_steps", OF_TASKS, Delete),
                ("model_calls", OF_TASKS, Delete),
            ],
        ),
        // One statement: attempts are referenced without cascade, so only it can take them.
        (
            "tasks",
            windows.tasks,
            TASKS,
            None,
            task_rows
                .into_iter()
                .chain([("tasks", "id = ANY($1)", Delete)])
                .collect(),
        ),
        (
            "audit",
            windows.audit,
            AUDIT,
            None,
            vec![("audit_events", "id = ANY($1)", Delete)],
        ),
    ];

    let mut counts = Vec::new();
    for (step, days, candidates, status, actions) in steps {
        let mut totals = vec![0_i64; actions.len()];
        let mut after = 0_i64;
        loop {
            let mut tx = pool.begin().await?;
            sqlx::query("SET LOCAL statement_timeout = '60s'")
                .execute(&mut *tx)
                .await?;
            let mut query = sqlx::query_scalar(candidates)
                .bind(days)
                .bind(after)
                .bind(batch);
            if let Some(status) = status {
                query = query.bind(status);
            }
            let ids: Vec<i64> = query.fetch_all(&mut *tx).await?;
            let Some(&last) = ids.last() else { break };
            after = last;
            for ((table, filter, act), total) in actions.iter().zip(&mut totals) {
                let sql = match (act, apply) {
                    (Delete, true) => format!("DELETE FROM {table} WHERE {filter}"),
                    (ClearOutputs, true) => format!(
                        "UPDATE {table} SET outputs_ref = NULL, outputs_summary = NULL WHERE {filter}"
                    ),
                    (ClearAnswer, true) => {
                        format!(
                            "UPDATE {table} SET answer = NULL, check_output = NULL WHERE {filter}"
                        )
                    }
                    (ClearDetail, true) => {
                        format!("UPDATE {table} SET detail = NULL WHERE {filter}")
                    }
                    _ => format!("SELECT count(*) FROM {table} WHERE {filter}"),
                };
                // Table names and filters are the constants above.
                let counting = sql.starts_with("SELECT");
                let sql = AssertSqlSafe(sql);
                *total += if counting {
                    let query = sqlx::query_scalar::<_, i64>(sql).bind(&ids);
                    query.fetch_one(&mut *tx).await?
                } else {
                    let query = sqlx::query(sql).bind(&ids);
                    query.execute(&mut *tx).await?.rows_affected() as i64
                };
            }
            tx.commit().await?;
        }
        for ((table, ..), total) in actions.iter().zip(totals) {
            counts.push((format!("{step}.{table}"), total));
        }
    }

    // ponytail: one statement per table, unbatched; batch it if a run ever hits the timeout.
    for table in ["sessions", "personal_access_tokens"] {
        // `least` skips a NULL revoked_at.
        let ended = "least(expires_at, revoked_at) < now() - make_interval(days => $1)";
        let mut tx = pool.begin().await?;
        sqlx::query("SET LOCAL statement_timeout = '60s'")
            .execute(&mut *tx)
            .await?;
        let total = if apply {
            let sql = AssertSqlSafe(format!("DELETE FROM {table} WHERE {ended}"));
            let query = sqlx::query(sql).bind(windows.credentials);
            query.execute(&mut *tx).await?.rows_affected() as i64
        } else {
            let sql = AssertSqlSafe(format!("SELECT count(*) FROM {table} WHERE {ended}"));
            let query = sqlx::query_scalar::<_, i64>(sql).bind(windows.credentials);
            query.fetch_one(&mut *tx).await?
        };
        tx.commit().await?;
        counts.push((format!("credentials.{table}"), total));
    }

    if apply {
        let tally: Map<String, Value> = counts.iter().map(|(k, n)| (k.clone(), json!(n))).collect();
        sqlx::query(
            "INSERT INTO audit_events (actor_type, action, target_type, outcome, payload) \
             VALUES ('system', 'retention.pruned', 'retention', 'success', $1)",
        )
        .bind(sqlx::types::Json(
            json!({"counts": tally, "windows_days": windows}),
        ))
        .execute(pool)
        .await?;
    }
    Ok(counts)
}
