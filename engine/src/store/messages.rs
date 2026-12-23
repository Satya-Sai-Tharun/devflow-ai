//! The conversation of a task, its tool calls and its model calls. Only the
//! runner that holds a task writes them.

use std::path::Path;

use serde_json::Value;
use sqlx::Row;
use sqlx::sqlite::SqliteConnection;

use super::events::{Actor, EventKind, Stage, append};
use super::providers::{conflict, failed};
use super::{Store, new_id, now_ms};
use crate::error::Error;
use crate::limits::Used;
use crate::provider::{Block, Message, Role, Usage};
use crate::runner::Claim;

/// A row of `tool_calls`.
#[derive(Debug, Clone)]
pub(crate) struct StoredCall {
    pub id: String,
    /// The provider's id, which the result quotes.
    pub call_id: String,
    pub tool: String,
    pub args: Value,
    pub status: String,
    pub output: Option<String>,
}

pub(crate) struct ModelCall<'a> {
    /// `work` or `compact`.
    pub purpose: &'a str,
    pub provider_name: &'a str,
    pub model: &'a str,
    pub usage: Usage,
    pub cost_microusd: Option<i64>,
    pub duration_ms: i64,
    pub error_code: Option<&'a str>,
}

fn unreadable() -> Error {
    Error::internal("A stored message could not be read.")
}

/// Refuses a writer that no longer holds the task.
async fn check_held(tx: &mut SqliteConnection, claim: &Claim) -> Result<(), Error> {
    let held: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM tasks WHERE id = ? AND runner_id = ? AND state = 'running'",
    )
    .bind(&claim.task.id)
    .bind(&claim.runner_id)
    .fetch_optional(tx)
    .await
    .map_err(failed)?;
    held.map(drop)
        .ok_or_else(|| conflict("Another DevFlow process is working on this task."))
}

pub(super) async fn insert_message(
    tx: &mut SqliteConnection,
    task: &str,
    role: Role,
    content: &[Block],
) -> Result<i64, Error> {
    let content = serde_json::to_string(content).map_err(|_| unreadable())?;
    sqlx::query_scalar(
        "INSERT INTO messages (task_id, seq, role, content, at)
         SELECT ?1, coalesce(max(seq), 0) + 1, ?2, ?3, ?4 FROM messages WHERE task_id = ?1
         RETURNING seq",
    )
    .bind(task)
    .bind(role.as_str())
    .bind(content)
    .bind(now_ms())
    .fetch_one(tx)
    .await
    .map_err(failed)
}

/// What is saved along with a reply.
#[derive(Clone, Copy)]
pub(crate) enum After<'a> {
    Nothing,
    /// The calls are not run, and this is their result.
    NotRun(&'a str),
    /// A message to the model.
    Say(&'a str),
}

impl Store {
    /// A transaction in which the caller holds the task.
    pub(crate) async fn held_by(
        &self,
        claim: &Claim,
    ) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, Error> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        check_held(&mut tx, claim).await?;
        Ok(tx)
    }

    pub(crate) async fn record_event(&self, claim: &Claim, kind: EventKind) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        append(&mut tx, &claim.task.id, Actor::Agent, kind).await?;
        tx.commit().await.map_err(failed)
    }

    pub(crate) async fn set_stage(&self, claim: &Claim, stage: Stage) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        sqlx::query("UPDATE tasks SET stage = ? WHERE id = ?")
            .bind(stage.as_str())
            .bind(&claim.task.id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        let kind = EventKind::StageChanged { stage };
        append(&mut tx, &claim.task.id, Actor::System, kind).await?;
        tx.commit().await.map_err(failed)
    }

    /// What the copy held when the agent began this task.
    pub(crate) async fn start_tree(&self, task: &str) -> Result<Option<String>, Error> {
        sqlx::query_scalar("SELECT start_tree FROM tasks WHERE id = ?")
            .bind(task)
            .fetch_one(&self.pool)
            .await
            .map_err(failed)
    }

    pub(crate) async fn set_start_tree(&self, claim: &Claim, tree: &str) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        sqlx::query("UPDATE tasks SET start_tree = ? WHERE id = ?")
            .bind(tree)
            .bind(&claim.task.id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        tx.commit().await.map_err(failed)
    }

    pub(crate) async fn set_workspace(
        &self,
        claim: &Claim,
        base_commit: &str,
        branch: &str,
        path: &Path,
    ) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        let path = path
            .to_str()
            .ok_or_else(|| Error::internal("The path of the task copy is not UTF-8."))?;
        sqlx::query("UPDATE tasks SET base_commit = ?, branch = ?, worktree_path = ? WHERE id = ?")
            .bind(base_commit)
            .bind(branch)
            .bind(path)
            .bind(&claim.task.id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        tx.commit().await.map_err(failed)
    }

    pub(crate) async fn set_summary(&self, claim: &Claim, summary: &str) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        let summary: String = summary.chars().take(20_000).collect();
        sqlx::query("UPDATE tasks SET summary = ? WHERE id = ?")
            .bind(summary)
            .bind(&claim.task.id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        tx.commit().await.map_err(failed)
    }

    /// What is sent to the model: without what a summary replaced.
    pub(crate) async fn conversation(&self, task: &str) -> Result<Vec<(i64, Message)>, Error> {
        let rows = sqlx::query(
            "SELECT seq, role, coalesce(sent_as, content) AS content FROM messages
             WHERE task_id = ? AND compacted = 0 ORDER BY seq",
        )
        .bind(task)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        rows.iter()
            .map(|row| {
                let role: String = row.try_get("role").map_err(failed)?;
                let content: String = row.try_get("content").map_err(failed)?;
                let message = Message {
                    role: Role::parse(&role).ok_or_else(unreadable)?,
                    content: serde_json::from_str(&content).map_err(|_| unreadable())?,
                };
                Ok((row.try_get("seq").map_err(failed)?, message))
            })
            .collect()
    }

    pub(crate) async fn append_message(
        &self,
        claim: &Claim,
        content: &[Block],
    ) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        insert_message(&mut tx, &claim.task.id, Role::User, content).await?;
        tx.commit().await.map_err(failed)
    }

    /// The model's message with a row for each tool call, all or nothing.
    /// `after` is what follows from how the reply stopped: in the same step, so
    /// that a kill cannot leave the reply looking like a whole one.
    pub(crate) async fn append_reply(
        &self,
        claim: &Claim,
        content: &[Block],
        after: After<'_>,
    ) -> Result<(), Error> {
        let task = &claim.task.id;
        let mut tx = self.held_by(claim).await?;
        let seq = insert_message(&mut tx, task, Role::Assistant, content).await?;
        for block in content {
            match block {
                Block::Text { text } => {
                    let kind = EventKind::AgentText { text: text.clone() };
                    append(&mut tx, task, Actor::Agent, kind).await?;
                }
                Block::ToolUse { id, name, input } => {
                    let not_run = match after {
                        After::NotRun(why) => Some(why),
                        _ => None,
                    };
                    sqlx::query(
                        "INSERT INTO tool_calls
                             (id, task_id, message_seq, call_id, tool, args, output, status,
                              finished_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
                             iif(?7 IS NULL, 'pending', 'failed'), iif(?7 IS NULL, NULL, ?8))",
                    )
                    .bind(new_id())
                    .bind(task)
                    .bind(seq)
                    .bind(id)
                    .bind(name)
                    .bind(input.to_string())
                    .bind(not_run)
                    .bind(now_ms())
                    .execute(&mut *tx)
                    .await
                    .map_err(failed)?;
                }
                _ => {}
            }
        }
        if let After::Say(text) = after {
            let go_on = [Block::Text { text: text.into() }];
            insert_message(&mut tx, task, Role::User, &go_on).await?;
        }
        tx.commit().await.map_err(failed)
    }

    /// The tool calls of one message, in the order the model made them.
    pub(crate) async fn calls(&self, task: &str, seq: i64) -> Result<Vec<StoredCall>, Error> {
        let rows = sqlx::query(
            "SELECT id, call_id, tool, args, status, output FROM tool_calls
             WHERE task_id = ? AND message_seq = ? ORDER BY rowid",
        )
        .bind(task)
        .bind(seq)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        rows.iter()
            .map(|row| {
                let text = |name: &str| row.try_get::<String, _>(name).map_err(failed);
                Ok(StoredCall {
                    id: text("id")?,
                    call_id: text("call_id")?,
                    tool: text("tool")?,
                    args: serde_json::from_str(&text("args")?).map_err(|_| unreadable())?,
                    status: text("status")?,
                    output: row.try_get("output").map_err(failed)?,
                })
            })
            .collect()
    }

    /// How often this exact call has failed in this task.
    pub(crate) async fn failures(&self, task: &str, call: &StoredCall) -> Result<i64, Error> {
        sqlx::query_scalar(
            "SELECT count(*) FROM tool_calls
             WHERE task_id = ? AND tool = ? AND args = ? AND status = 'failed'",
        )
        .bind(task)
        .bind(&call.tool)
        .bind(call.args.to_string())
        .fetch_one(&self.pool)
        .await
        .map_err(failed)
    }

    pub(crate) async fn start_call(
        &self,
        claim: &Claim,
        call: &StoredCall,
        description: &str,
    ) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        sqlx::query("UPDATE tool_calls SET status = 'running', started_at = ? WHERE id = ?")
            .bind(now_ms())
            .bind(&call.id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        let kind = EventKind::ToolStarted {
            tool: call.tool.clone(),
            description: description.into(),
        };
        append(&mut tx, &claim.task.id, Actor::Agent, kind).await?;
        tx.commit().await.map_err(failed)
    }

    pub(crate) async fn finish_call(
        &self,
        claim: &Claim,
        call: &StoredCall,
        description: &str,
        status: &str,
        output: &str,
        exit_code: Option<i32>,
    ) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        let now = now_ms();
        let started: Option<i64> = sqlx::query_scalar(
            "UPDATE tool_calls SET status = ?1, output = ?2, exit_code = ?3, finished_at = ?4
             WHERE id = ?5 RETURNING started_at",
        )
        .bind(status)
        .bind(output)
        .bind(exit_code)
        .bind(now)
        .bind(&call.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
        let kind = EventKind::ToolFinished {
            tool: call.tool.clone(),
            description: description.into(),
            status: status.into(),
            duration_ms: started.map_or(0, |at| (now - at).max(0)),
        };
        append(&mut tx, &claim.task.id, Actor::Agent, kind).await?;
        tx.commit().await.map_err(failed)
    }

    pub(crate) async fn record_model_call(
        &self,
        claim: &Claim,
        call: ModelCall<'_>,
    ) -> Result<(), Error> {
        let count = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        let outcome = if call.error_code.is_some() {
            "error"
        } else {
            "ok"
        };
        let mut tx = self.held_by(claim).await?;
        sqlx::query(
            "INSERT INTO model_calls (id, task_id, purpose, provider_name, model, input_tokens,
                 output_tokens, cache_read_tokens, cache_write_tokens, cost_microusd,
                 duration_ms, outcome, error_code, at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new_id())
        .bind(&claim.task.id)
        .bind(call.purpose)
        .bind(call.provider_name)
        .bind(call.model)
        .bind(count(call.usage.input))
        .bind(count(call.usage.output))
        .bind(count(call.usage.cache_read))
        .bind(count(call.usage.cache_write))
        .bind(call.cost_microusd)
        .bind(call.duration_ms.max(0))
        .bind(outcome)
        .bind(call.error_code)
        .bind(now_ms())
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
        let total = used(&mut tx, &claim.task.id).await?;
        let kind = EventKind::Usage {
            total_tokens: total.tokens,
            cost_microusd: total.cost_microusd,
        };
        append(&mut tx, &claim.task.id, Actor::System, kind).await?;
        tx.commit().await.map_err(failed)
    }

    /// The tokens the model last reported reading for this task. 0 when unknown.
    pub(crate) async fn last_input(&self, task: &str) -> Result<u64, Error> {
        let input: Option<i64> = sqlx::query_scalar(
            "SELECT input_tokens + cache_read_tokens + cache_write_tokens FROM model_calls
             WHERE task_id = ? AND purpose = 'work' AND outcome = 'ok'
             ORDER BY rowid DESC LIMIT 1",
        )
        .bind(task)
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?;
        Ok(input.and_then(|n| u64::try_from(n).ok()).unwrap_or(0))
    }

    /// Changes what is sent, all or nothing: `sent` in place of the content of
    /// those messages, and `dropped` not at all.
    pub(crate) async fn compact(
        &self,
        claim: &Claim,
        sent: &[(i64, Vec<Block>)],
        dropped: &[i64],
    ) -> Result<(), Error> {
        let task = &claim.task.id;
        let mut tx = self.held_by(claim).await?;
        let mut replaced = dropped.len();
        for (seq, content) in sent {
            let content = serde_json::to_string(content).map_err(|_| unreadable())?;
            let changed = sqlx::query(
                "UPDATE messages SET sent_as = ?1
                 WHERE task_id = ?2 AND seq = ?3 AND coalesce(sent_as, content) <> ?1",
            )
            .bind(content)
            .bind(task)
            .bind(seq)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
            replaced += changed.rows_affected() as usize;
        }
        for seq in dropped {
            sqlx::query("UPDATE messages SET compacted = 1 WHERE task_id = ? AND seq = ?")
                .bind(task)
                .bind(seq)
                .execute(&mut *tx)
                .await
                .map_err(failed)?;
        }
        let kind = EventKind::ConversationCompacted {
            messages: replaced as i64,
        };
        append(&mut tx, task, Actor::System, kind).await?;
        tx.commit().await.map_err(failed)
    }

    pub async fn used(&self, task: &str) -> Result<Used, Error> {
        let mut conn = self.pool.acquire().await.map_err(failed)?;
        used(&mut conn, task).await
    }
}

async fn used(conn: &mut SqliteConnection, task: &str) -> Result<Used, Error> {
    // One call without a price makes the whole cost unknown, never a part of it.
    let (tokens, cost, unpriced): (i64, i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(input_tokens + output_tokens
                     + cache_read_tokens + cache_write_tokens), 0),
             coalesce(sum(cost_microusd), 0),
             coalesce(sum(cost_microusd IS NULL AND input_tokens + output_tokens
                     + cache_read_tokens + cache_write_tokens > 0), 0)
         FROM model_calls WHERE task_id = ?",
    )
    .bind(task)
    .fetch_one(&mut *conn)
    .await
    .map_err(failed)?;
    let turns: u32 = sqlx::query_scalar(
        // Messages copied from a task this one follows are older than it.
        "SELECT count(*) FROM messages WHERE task_id = ?1 AND role = 'assistant' AND at >=
             coalesce((SELECT max(at) + 1 FROM task_events WHERE task_id = ?1
                     AND kind = 'status_changed' AND actor = 'user'
                     AND data ->> 'from' = 'blocked' AND data ->> 'to' = 'queued'),
                 (SELECT created_at FROM tasks WHERE id = ?1))",
    )
    .bind(task)
    .fetch_one(conn)
    .await
    .map_err(failed)?;
    Ok(Used {
        tokens,
        cost_microusd: (unpriced == 0).then_some(cost),
        turns,
    })
}
