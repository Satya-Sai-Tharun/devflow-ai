//! The timeline of a task, which is also its audit record (docs/API_CONTRACTS.md, "Events").

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::sqlite::SqliteConnection;

use super::providers::failed;
use super::{Store, now_ms};
use crate::error::Error;
use crate::task::State;

words!(Actor {
    User = "user",
    Agent = "agent",
    System = "system",
});

words!(Stage {
    Preparing = "preparing",
    Working = "working",
    Checking = "checking",
});

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct Event {
    pub seq: i64,
    pub at: i64,
    #[serde(flatten)]
    #[ts(flatten)]
    pub kind: EventKind,
    pub actor: Actor,
}

/// A step of the agent's plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
pub struct PlanStep {
    pub text: String,
    pub status: String,
}

/// The stored kinds. The variant name goes in `task_events.kind`, its fields in `data`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum EventKind {
    /// `from` is `None` when the task is created. `reason` is a terminal or block reason.
    StatusChanged {
        from: Option<State>,
        to: State,
        reason: Option<String>,
    },
    StageChanged {
        stage: Stage,
    },
    AgentText {
        text: String,
    },
    PlanUpdated {
        steps: Vec<PlanStep>,
    },
    ToolStarted {
        tool: String,
        description: String,
    },
    ToolFinished {
        tool: String,
        description: String,
        status: String,
        duration_ms: i64,
    },
    ApprovalRequested {
        approval_id: String,
        action: String,
    },
    ApprovalDecided {
        approval_id: String,
        action: String,
        decision: String,
    },
    CheckFinished {
        round: u32,
        name: String,
        status: String,
        duration_ms: i64,
    },
    Usage {
        total_tokens: i64,
        cost_microusd: Option<i64>,
    },
    ChangesUpdated {
        files_changed: i64,
        insertions: i64,
        deletions: i64,
    },
    ConversationCompacted {
        messages: i64,
    },
}

impl EventKind {
    /// The `kind` and `data` columns.
    fn to_stored(&self) -> Result<(String, String), Error> {
        let mut value = serde_json::to_value(self).map_err(|_| unreadable())?;
        let data = value["data"].take().to_string();
        let kind = value["kind"].as_str().ok_or_else(unreadable)?.to_owned();
        Ok((kind, data))
    }

    fn from_stored(kind: &str, data: &str) -> Result<Self, Error> {
        let data: Value = serde_json::from_str(data).map_err(|_| unreadable())?;
        serde_json::from_value(json!({ "kind": kind, "data": data })).map_err(|_| unreadable())
    }
}

fn unreadable() -> Error {
    Error::internal("A stored event could not be read.")
}

/// Adds the next event of a task and returns its number. The caller's transaction must have
/// begun with `BEGIN IMMEDIATE`, so that no other process takes the same number.
pub(crate) async fn append(
    tx: &mut SqliteConnection,
    task: &str,
    actor: Actor,
    kind: EventKind,
) -> Result<i64, Error> {
    let (kind, data) = kind.to_stored()?;
    // Never earlier than the event before it or the task's last write, even if the clock went
    // backwards.
    sqlx::query_scalar(
        "INSERT INTO task_events (task_id, seq, at, kind, actor, data)
         SELECT ?1, coalesce(last.seq, 0) + 1,
             max(?2, coalesce(last.at, 0), (SELECT updated_at FROM tasks WHERE id = ?1)), ?3, ?4, ?5
         FROM (SELECT 1) LEFT JOIN (
             SELECT seq, at FROM task_events WHERE task_id = ?1 ORDER BY seq DESC LIMIT 1
         ) AS last
         RETURNING seq",
    )
    .bind(task)
    .bind(now_ms())
    .bind(kind)
    .bind(actor.as_str())
    .bind(data)
    .fetch_one(tx)
    .await
    .map_err(failed)
}

impl Store {
    /// The events of a task with a number above `seq`, oldest first.
    pub async fn events_after(&self, task: &str, seq: i64) -> Result<Vec<Event>, Error> {
        let rows = sqlx::query(
            "SELECT seq, at, kind, actor, data FROM task_events
             WHERE task_id = ? AND seq > ? ORDER BY seq",
        )
        .bind(task)
        .bind(seq)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        rows.iter()
            .map(|row| {
                let kind: String = row.try_get("kind").map_err(failed)?;
                let data: String = row.try_get("data").map_err(failed)?;
                let actor: String = row.try_get("actor").map_err(failed)?;
                Ok(Event {
                    seq: row.try_get("seq").map_err(failed)?,
                    at: row.try_get("at").map_err(failed)?,
                    kind: EventKind::from_stored(&kind, &data)?,
                    actor: Actor::parse(&actor).ok_or_else(unreadable)?,
                })
            })
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::paths::DataDir;
    use crate::store::{NewTask, Store, Task};

    /// A store with one queued task.
    pub(crate) async fn open() -> (tempfile::TempDir, DataDir, Store, Task) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = DataDir::at(tmp.path().to_owned()).unwrap();
        let store = Store::open(&dir).await.unwrap();
        sqlx::query(
            "INSERT INTO projects (id, name, path, created_at, last_opened_at)
             VALUES ('p', 'p', '/p', 0, 0)",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO providers (id, kind, name, base_url, created_at)
             VALUES ('v', 'anthropic', 'v', 'https://example.com', 0)",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        let task = store
            .create_task(NewTask {
                project_id: "p".into(),
                parent_id: None,
                prompt: "x".into(),
                provider_id: "v".into(),
                model: "m".into(),
                token_limit: 1,
                cost_limit_microusd: None,
            })
            .await
            .unwrap();
        (tmp, dir, store, task)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn events_are_numbered_without_gaps() {
        let (_tmp, dir, first, task) = open().await;
        let second = Store::open(&dir).await.unwrap();

        let writers = [first.clone(), second].map(|store| {
            let id = task.id.clone();
            tokio::spawn(async move {
                for _ in 0..100 {
                    let mut tx = store.pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
                    let kind = EventKind::AgentText { text: "x".into() };
                    append(&mut tx, &id, Actor::Agent, kind).await.unwrap();
                    tx.commit().await.unwrap();
                }
            })
        });
        for writer in writers {
            writer.await.unwrap();
        }

        let events = first.events_after(&task.id, 0).await.unwrap();
        let numbers: Vec<_> = events.iter().map(|event| event.seq).collect();
        assert_eq!(numbers, (1..=201).collect::<Vec<_>>());
        assert!(events.is_sorted_by_key(|event| event.at));
    }

    #[test]
    fn each_kind_is_stored_under_its_documented_word() {
        let kinds = [
            EventKind::StatusChanged {
                from: None,
                to: State::Queued,
                reason: None,
            },
            EventKind::StageChanged {
                stage: Stage::Checking,
            },
            EventKind::AgentText { text: "t".into() },
            EventKind::PlanUpdated {
                steps: vec![PlanStep {
                    text: "t".into(),
                    status: "done".into(),
                }],
            },
            EventKind::ToolStarted {
                tool: "t".into(),
                description: "d".into(),
            },
            EventKind::ToolFinished {
                tool: "t".into(),
                description: "d".into(),
                status: "succeeded".into(),
                duration_ms: 1,
            },
            EventKind::ApprovalRequested {
                approval_id: "a".into(),
                action: "x".into(),
            },
            EventKind::ApprovalDecided {
                approval_id: "a".into(),
                action: "x".into(),
                decision: "decline".into(),
            },
            EventKind::CheckFinished {
                round: 1,
                name: "n".into(),
                status: "passed".into(),
                duration_ms: 1,
            },
            EventKind::Usage {
                total_tokens: 1,
                cost_microusd: None,
            },
            EventKind::ChangesUpdated {
                files_changed: 1,
                insertions: 2,
                deletions: 3,
            },
            EventKind::ConversationCompacted { messages: 4 },
        ];

        let mut words = Vec::new();
        for kind in kinds {
            let (word, data) = kind.to_stored().unwrap();
            assert_eq!(EventKind::from_stored(&word, &data).unwrap(), kind);
            words.push(word);
        }
        // docs/API_CONTRACTS.md, "Events".
        assert_eq!(
            words.join(" "),
            "status_changed stage_changed agent_text plan_updated tool_started tool_finished \
             approval_requested approval_decided check_finished usage changes_updated \
             conversation_compacted"
        );
    }
}
