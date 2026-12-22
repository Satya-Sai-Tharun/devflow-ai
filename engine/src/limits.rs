//! What a task has used, and when it has used enough (SPEC.md, limits). A limit
//! is checked before each model call, so one call can pass it.

use crate::store::Task;

/// Model turns a task may take before it pauses, counted from the last continue.
const MAX_TURNS: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct Used {
    /// Input and output together, cached input included.
    pub tokens: i64,
    /// `None` when the price of any of it is unknown.
    pub cost_microusd: Option<i64>,
    pub turns: u32,
}

pub fn reached(task: &Task, used: &Used) -> bool {
    why(task, used).is_some()
}

/// Which limit was reached, as the user is told.
pub(crate) fn why(task: &Task, used: &Used) -> Option<String> {
    if used.tokens >= task.token_limit {
        return Some(format!(
            "The task reached its limit of {} tokens. Raise the limit to continue.",
            task.token_limit
        ));
    }
    if let (Some(limit), Some(cost)) = (task.cost_limit_microusd, used.cost_microusd)
        && cost >= limit
    {
        return Some(format!(
            "The task reached its cost limit of US${:.2}. Raise the limit to continue.",
            limit as f64 / 1_000_000.0
        ));
    }
    (used.turns >= MAX_TURNS)
        .then(|| format!("The model took {MAX_TURNS} turns. Continue to give it {MAX_TURNS} more."))
}
