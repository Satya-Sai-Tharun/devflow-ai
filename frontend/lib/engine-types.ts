// Made by `engine/src/wire.rs`. Do not edit: see docs/API_CONTRACTS.md.

export type ErrorCode = "invalid_input" | "not_found" | "conflict" | "git_missing" | "not_a_repository" | "no_commits" | "provider_auth" | "provider_credit" | "provider_unavailable" | "provider_rejected" | "keychain_unavailable" | "apply_dirty" | "apply_conflict" | "database_newer" | "internal";

export type ErrorData = { code: ErrorCode, 
/**
 * Can be shown to a person.
 */
message: string, detail: string | null, };

export type State = "queued" | "running" | "needs_approval" | "blocked" | "completed" | "failed" | "cancelled";

export type TerminalReason = "completed_verified" | "completed_partial" | "verification_failed" | "approval_rejected" | "approval_expired" | "retries_exhausted" | "internal_error" | "cancelled_by_request";

export type BlockReason = "provider_auth" | "provider_credit" | "provider_unavailable" | "budget_reached" | "interrupted" | "setup_failed" | "workspace_missing";

export type Stage = "preparing" | "working" | "checking";

export type Actor = "user" | "agent" | "system";

export type ChangeStatus = "open" | "applied" | "branch_kept" | "discarded";

export type ProviderKind = "anthropic" | "openai_compatible";

export type Theme = "system" | "light" | "dark";

export type Task = { id: string, project_id: string, parent_id: string | null, title: string, prompt: string, 
/**
 * `None` once the provider was deleted.
 */
provider_id: string | null, model: string, state: State, terminal_reason: TerminalReason | null, block_reason: BlockReason | null, stage: Stage | null, summary: string | null, base_commit: string | null, branch: string | null, worktree_path: string | null, token_limit: number, cost_limit_microusd: number | null, cancel_requested_at: number | null, runner_id: string | null, heartbeat_at: number | null, created_at: number, updated_at: number, started_at: number | null, finished_at: number | null, };

export type Approval = { id: string, task_id: string, action: string, 
/**
 * The exact command.
 */
detail: string, requested_at: number, expires_at: number, };

export type ChangeSet = { task_id: string, head_commit: string, files_changed: number, insertions: number, deletions: number, status: ChangeStatus, created_at: number, decided_at: number | null, };

export type CheckRun = { id: string, 
/**
 * 1 for the first time the checks ran in this task.
 */
round: number, name: string, command: string, 
/**
 * `passed`, `failed`, `timed_out`, `running` or `not_run`.
 */
status: string, exit_code: number | null, output: string | null, };

export type Used = { 
/**
 * Input and output together, cached input included.
 */
tokens: number, 
/**
 * `None` when the price of any of it is unknown.
 */
cost_microusd: number | null, turns: number, };

export type PlanStep = { text: string, status: string, };

export type EventKind = { "kind": "status_changed", "data": { from: State | null, to: State, reason: string | null, } } | { "kind": "stage_changed", "data": { stage: Stage, } } | { "kind": "agent_text", "data": { text: string, } } | { "kind": "plan_updated", "data": { steps: Array<PlanStep>, } } | { "kind": "tool_started", "data": { tool: string, description: string, } } | { "kind": "tool_finished", "data": { tool: string, description: string, status: string, duration_ms: number, } } | { "kind": "approval_requested", "data": { approval_id: string, action: string, } } | { "kind": "approval_decided", "data": { approval_id: string, action: string, decision: string, } } | { "kind": "check_finished", "data": { round: number, name: string, status: string, duration_ms: number, } } | { "kind": "usage", "data": { total_tokens: number, cost_microusd: number | null, } } | { "kind": "changes_updated", "data": { files_changed: number, insertions: number, deletions: number, } } | { "kind": "conversation_compacted", "data": { messages: number, } };

export type Event = { seq: number, at: number, actor: Actor, } & ({ "kind": "status_changed", "data": { from: State | null, to: State, reason: string | null, } } | { "kind": "stage_changed", "data": { stage: Stage, } } | { "kind": "agent_text", "data": { text: string, } } | { "kind": "plan_updated", "data": { steps: Array<PlanStep>, } } | { "kind": "tool_started", "data": { tool: string, description: string, } } | { "kind": "tool_finished", "data": { tool: string, description: string, status: string, duration_ms: number, } } | { "kind": "approval_requested", "data": { approval_id: string, action: string, } } | { "kind": "approval_decided", "data": { approval_id: string, action: string, decision: string, } } | { "kind": "check_finished", "data": { round: number, name: string, status: string, duration_ms: number, } } | { "kind": "usage", "data": { total_tokens: number, cost_microusd: number | null, } } | { "kind": "changes_updated", "data": { files_changed: number, insertions: number, deletions: number, } } | { "kind": "conversation_compacted", "data": { messages: number, } });

export type Live = { "kind": "text_delta", "data": { text: string, } } | { "kind": "text_restart" } | { "kind": "command_output", "data": { text: string, } };

export type Check = { name: string, command: string, timeout_s: number, };

export type Project = { 
/**
 * Empty for a project that is not saved yet.
 */
id: string, name: string, 
/**
 * Stored in its canonical form, so that one folder is one project.
 */
path: string, provider_id: string | null, model: string | null, setup_command: string | null, 
/**
 * The container image its commands run in. `None` runs them on this computer.
 */
container_image: string | null, 
/**
 * Whether checks and the agent's commands may use the network in the container.
 */
container_network: boolean, 
/**
 * Set by the store.
 */
created_at: number, last_opened_at: number, 
/**
 * What proves a change works, in the order it runs.
 */
checks: Array<Check>, };

export type ProjectView = { 
/**
 * Tasks that wait for the user.
 */
waiting: number, 
/**
 * Empty for a project that is not saved yet.
 */
id: string, name: string, 
/**
 * Stored in its canonical form, so that one folder is one project.
 */
path: string, provider_id: string | null, model: string | null, setup_command: string | null, 
/**
 * The container image its commands run in. `None` runs them on this computer.
 */
container_image: string | null, 
/**
 * Whether checks and the agent's commands may use the network in the container.
 */
container_network: boolean, 
/**
 * Set by the store.
 */
created_at: number, last_opened_at: number, 
/**
 * What proves a change works, in the order it runs.
 */
checks: Array<Check>, };

export type CommandRule = { id: string, project_id: string, 
/**
 * The whole command, exactly. Never a prefix or a pattern.
 */
command: string, created_at: number, };

export type Provider = { 
/**
 * Empty for a provider that is not saved yet.
 */
id: string, kind: ProviderKind, name: string, base_url: string, needs_key: boolean, default_model: string | null, last_checked_at: number | null, last_check_error: string | null, 
/**
 * Set by the store.
 */
created_at: number, };

export type ProviderView = { has_key: boolean, 
/**
 * Empty for a provider that is not saved yet.
 */
id: string, kind: ProviderKind, name: string, base_url: string, needs_key: boolean, default_model: string | null, last_checked_at: number | null, last_check_error: string | null, 
/**
 * Set by the store.
 */
created_at: number, };

export type ModelInfo = { id: string, name: string, context_window: number | null, };

export type FolderInfo = { root: string, name: string, 
/**
 * `None` when `HEAD` is detached.
 */
branch: string | null, head: string, dirty_files: number, submodules: boolean, 
/**
 * Suggested from the files. The user decides.
 */
setup: string | null, checks: Array<Check>, };

export type FileDiff = { path: string, 
/**
 * A unified diff of this file.
 */
text: string, truncated: boolean, };

export type Settings = { token_limit: number, 
/**
 * `None` for no cost limit.
 */
cost_limit_microusd: number | null, max_running: number, theme: Theme, check_for_updates: boolean, command_notice_seen: boolean, };

export type NewRequest = { project_id: string, prompt: string, provider_id?: string, model?: string, token_limit?: number, cost_limit_microusd?: number, };

export type AppStatus = { version: string, data_folder: string, data_bytes: number, 
/**
 * `None` when Git is not installed.
 */
git_version: string | null, 
/**
 * There is a provider and a project.
 */
setup_done: boolean, };

export type TaskRow = { change: ChangeSet | null, id: string, project_id: string, parent_id: string | null, title: string, prompt: string, 
/**
 * `None` once the provider was deleted.
 */
provider_id: string | null, model: string, state: State, terminal_reason: TerminalReason | null, block_reason: BlockReason | null, stage: Stage | null, summary: string | null, base_commit: string | null, branch: string | null, worktree_path: string | null, token_limit: number, cost_limit_microusd: number | null, cancel_requested_at: number | null, runner_id: string | null, heartbeat_at: number | null, created_at: number, updated_at: number, started_at: number | null, finished_at: number | null, };

export type TaskView = { task: Task, approval: Approval | null, 
/**
 * Every round, oldest first.
 */
checks: Array<CheckRun>, change: ChangeSet | null, used: Used, };

export type Decision = "allow_once" | "allow_always" | "decline" | "stop";

export type SaveProvider = { provider: Provider, key?: string, };

export type ProviderId = { provider_id: string, };

export type PresetId = { preset: string, };

export type Folder = { path: string, };

export type ProjectInput = { project: Project, };

export type ProjectId = { project_id: string, };

export type RuleId = { rule_id: string, };

export type ListTasks = { project_id?: string, before?: string, limit?: number, };

export type TaskId = { task_id: string, };

export type GetDiff = { task_id: string, path?: string, };

export type ContinueTask = { task_id: string, token_limit?: number, cost_limit_microusd?: number, provider_id?: string, model?: string, };

export type FollowUp = { task_id: string, prompt: string, };

export type Decide = { approval_id: string, decision: Decision, };

export type FollowTask = { task_id: string, after_seq: number, };

export type FollowId = { follow_id: number, };

export type SaveSettings = { settings: Settings, };

export type SavePath = { path: string, };

export type FollowEvent = Event | Live;

export const presets = [
  {
    "base_url": "https://api.anthropic.com",
    "id": "anthropic",
    "key_page": "https://platform.claude.com/settings/keys",
    "kind": "anthropic",
    "name": "Anthropic",
    "needs_key": true
  },
  {
    "base_url": "https://api.openai.com/v1",
    "id": "openai",
    "key_page": "https://platform.openai.com/api-keys",
    "kind": "openai_compatible",
    "name": "OpenAI",
    "needs_key": true
  },
  {
    "base_url": "https://generativelanguage.googleapis.com/v1beta/openai",
    "id": "gemini",
    "key_page": "https://aistudio.google.com/apikey",
    "kind": "openai_compatible",
    "name": "Google Gemini",
    "needs_key": true
  },
  {
    "base_url": "https://openrouter.ai/api/v1",
    "id": "openrouter",
    "key_page": "https://openrouter.ai/settings/keys",
    "kind": "openai_compatible",
    "name": "OpenRouter",
    "needs_key": true
  },
  {
    "base_url": "http://localhost:11434/v1",
    "id": "ollama",
    "key_page": null,
    "kind": "openai_compatible",
    "name": "Ollama",
    "needs_key": false
  },
  {
    "base_url": "http://localhost:1234/v1",
    "id": "lmstudio",
    "key_page": null,
    "kind": "openai_compatible",
    "name": "LM Studio",
    "needs_key": false
  }
] as const;
