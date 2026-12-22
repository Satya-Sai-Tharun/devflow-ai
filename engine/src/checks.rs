//! Running the project's checks (docs/AGENT_RUNTIME.md, "Checks"). Only an exit
//! code of 0 is a pass, and the content has to be what it was before.

use std::time::Duration;

use crate::die::die;
use crate::error::{Error, ErrorCode};
use crate::repo::changes;
use crate::repo::worktree::Worktree;
use crate::runner::Claim;
use crate::store::projects::Check;
use crate::store::{CheckRun, Store};
use crate::tools::command::End;
use crate::tools::container::Place;

pub(crate) struct Round {
    pub runs: Vec<CheckRun>,
    /// The first check that passed and changed files.
    pub changed: Option<String>,
}

impl Round {
    pub fn passed(&self) -> bool {
        self.runs.iter().all(|r| r.status == "passed")
    }
}

/// Runs every check, one after the other and without asking: the user saved them.
/// `None` when the task was cancelled.
pub(crate) async fn run_checks(
    store: &Store,
    claim: &Claim,
    tree: &Worktree,
    place: &Place,
    checks: &[Check],
    live: &tokio::sync::broadcast::Sender<(String, crate::wire::Live)>,
) -> Result<Option<Round>, Error> {
    let (round, ids) = store.start_round(claim, checks).await?;
    let mut runs = Vec::new();
    let mut changed = None;
    let mut before = changes::tree_id(tree).await?;
    for (check, id) in checks.iter().zip(ids) {
        if claim.cancel.is_cancelled() {
            return Ok(None);
        }
        store.start_check(claim, &id).await?;
        let limit = Duration::from_secs(check.timeout_s.into());
        let result = place
            .run(
                &check.command,
                &tree.path,
                limit,
                &claim.cancel,
                &mut crate::wire::output(live, &claim.task.id),
            )
            .await;
        die("checking");
        let mut done = CheckRun {
            id,
            round,
            name: check.name.clone(),
            command: check.command.clone(),
            status: "failed".into(),
            exit_code: None,
            output: None,
        };
        let duration_ms = match result {
            Ok(result) => {
                match result.end {
                    End::Exited if result.exit_code == Some(0) => done.status = "passed".into(),
                    End::Exited => {}
                    End::TimedOut => done.status = "timed_out".into(),
                    End::Cancelled => done.status = "not_run".into(),
                }
                done.exit_code = result.exit_code.filter(|_| result.end == End::Exited);
                done.output = Some(crate::tools::command::shorten(&result.output, OUTPUT_CHARS));
                result.duration_ms
            }
            Err(e) if e.code == ErrorCode::InvalidInput => {
                done.output = Some(e.message);
                0
            }
            Err(e) => return Err(e),
        };
        let after = changes::tree_id(tree).await?;
        if after != before && done.status == "passed" {
            done.status = "failed".into();
            changed.get_or_insert_with(|| check.name.clone());
        }
        before = after;
        store.finish_check(claim, &done, duration_ms).await?;
        if done.status == "not_run" {
            return Ok(None);
        }
        runs.push(done);
    }
    Ok(Some(Round { runs, changed }))
}

/// How much of one check's output is kept.
const OUTPUT_CHARS: usize = 8000;
