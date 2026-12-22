//! Tokens, cost and turns: a task pauses when it has used what it was given
//! (SPEC.md, limits).

mod common;

use common::world::*;
use devflow_engine::Continue;
use devflow_engine::provider::Stop;
use devflow_engine::provider::fake::Step;
use devflow_engine::store::{EventKind, NewTask, Task};
use devflow_engine::task::{BlockReason, State};
use serde_json::json;

/// A turn that does something harmless. Each reply uses 15 tokens.
fn step() -> Step {
    tools(vec![call("p", "update_plan", json!({ "steps": [] }))])
}

fn steps(n: usize) -> Vec<Step> {
    let mut script: Vec<Step> = (0..n).map(|_| step()).collect();
    script.push(finish("done"));
    script
}

async fn with_script(script: Vec<Step>) -> World {
    world(&[("a.txt", "one\n")], script, None).await
}

async fn run(w: &World, model: &str, tokens: i64, cost: Option<i64>) -> Task {
    let new = NewTask {
        project_id: w.project.id.clone(),
        parent_id: None,
        prompt: "Do the thing".into(),
        provider_id: w.provider.clone(),
        model: model.into(),
        token_limit: tokens,
        cost_limit_microusd: cost,
    };
    let id = w.store.create_task(new).await.unwrap().id;
    w.engine.start(devflow_engine::Scope::All);
    w.ended(&id).await
}

async fn go_on(w: &World, task: &Task, change: Continue) -> Task {
    w.engine.continue_task(&task.id, change).await.unwrap();
    w.ended(&task.id).await
}

/// The provider whose prices are in the table.
async fn priced(w: &World) {
    w.sql("UPDATE providers SET base_url = 'https://api.anthropic.com'")
        .await;
}

fn paused(task: &Task, why: &str) {
    assert_eq!(task.state, State::Blocked, "{:?}", task.summary);
    assert_eq!(task.block_reason, Some(BlockReason::BudgetReached));
    let summary = task.summary.as_deref().unwrap();
    assert!(summary.contains(why), "{summary}");
}

#[tokio::test]
async fn reaching_the_token_limit_pauses() {
    let w = with_script(steps(5)).await;

    let task = run(&w, "m", 20, None).await;

    paused(&task, "token");
    assert_eq!(w.fake.requests().len(), 2);
    assert_eq!(w.store.used(&task.id).await.unwrap().tokens, 30);
}

#[tokio::test]
async fn reaching_the_cost_limit_pauses() {
    let w = with_script(steps(5)).await;
    priced(&w).await;

    let task = run(&w, "claude-fable-5", 1_000_000, Some(1)).await;

    paused(&task, "cost");
    assert_eq!(w.fake.requests().len(), 1);
    assert!(w.store.used(&task.id).await.unwrap().cost_microusd.unwrap() > 1);
}

#[tokio::test]
async fn reaching_the_turn_limit_pauses_and_turns_count_from_the_last_continue() {
    let w = with_script(steps(110)).await;

    let task = run(&w, "m", 1_000_000, None).await;

    paused(&task, "turns");
    assert_eq!(w.fake.requests().len(), 100);
    assert_eq!(w.store.used(&task.id).await.unwrap().turns, 100);

    let task = go_on(&w, &task, Continue::default()).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    let used = w.store.used(&task.id).await.unwrap();
    assert_eq!((used.turns, used.tokens), (11, 111 * 15));
}

#[tokio::test]
async fn raising_the_limit_continues_and_not_raising_it_pauses_again_at_once() {
    let w = with_script(steps(3)).await;
    let task = run(&w, "m", 20, None).await;

    let task = go_on(&w, &task, Continue::default()).await;

    paused(&task, "token");
    assert_eq!(w.fake.requests().len(), 2);

    let more = Continue {
        token_limit: Some(10_000),
        ..Continue::default()
    };
    let task = go_on(&w, &task, more).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
}

#[tokio::test]
async fn failed_calls_count_when_usage_is_known() {
    // A reply with nothing in it cannot be used, and was paid for all the same.
    let w = with_script(vec![reply(Stop::EndTurn, Vec::new()), finish("done")]).await;

    let task = run(&w, "m", 10, None).await;

    paused(&task, "token");
    assert_eq!(w.fake.requests().len(), 1);
}

#[tokio::test]
async fn an_unknown_price_uses_only_tokens() {
    let w = with_script(steps(2)).await;

    let task = run(&w, "m", 1_000_000, Some(1)).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    assert_eq!(w.store.used(&task.id).await.unwrap().cost_microusd, None);
}

#[tokio::test]
async fn changing_the_model_in_the_middle_keeps_the_total_and_an_unknown_part_hides_the_cost() {
    let w = with_script(steps(3)).await;
    priced(&w).await;
    let task = run(&w, "claude-fable-5", 20, None).await;
    assert!(
        w.store
            .used(&task.id)
            .await
            .unwrap()
            .cost_microusd
            .is_some()
    );

    let change = Continue {
        token_limit: Some(10_000),
        model: Some("a-model-without-a-price".into()),
        ..Continue::default()
    };
    let task = go_on(&w, &task, change).await;

    let used = w.store.used(&task.id).await.unwrap();
    assert_eq!((used.tokens, used.cost_microusd), (4 * 15, None));
}

#[tokio::test]
async fn each_call_reports_what_has_been_used() {
    let w = with_script(steps(1)).await;

    let task = run(&w, "m", 1_000_000, None).await;

    let events = w.store.events_after(&task.id, 0).await.unwrap();
    let totals: Vec<i64> = events
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::Usage { total_tokens, .. } => Some(total_tokens),
            _ => None,
        })
        .collect();
    assert_eq!(totals, [15, 30]);
}
