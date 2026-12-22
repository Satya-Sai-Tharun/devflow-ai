-- DevFlow local database (docs/DATABASE.md). SQLite 3.37 or later, for STRICT tables.
-- IDs are UUIDv7 text and times are Unix milliseconds in UTC; the application supplies both.
-- API keys are never stored here: they live in the operating system keychain.

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL CHECK (json_valid(value))
) STRICT;

CREATE TABLE providers (
    id               TEXT PRIMARY KEY,
    kind             TEXT NOT NULL CHECK (kind IN ('anthropic', 'openai_compatible')),
    name             TEXT NOT NULL UNIQUE CHECK (length(name) BETWEEN 1 AND 100),
    base_url         TEXT NOT NULL,
    needs_key        INTEGER NOT NULL DEFAULT 1 CHECK (needs_key IN (0, 1)),
    default_model    TEXT,
    last_checked_at  INTEGER,
    last_check_error TEXT,
    created_at       INTEGER NOT NULL
) STRICT;

CREATE TABLE projects (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    -- The canonical path of the repository's top folder.
    path           TEXT NOT NULL UNIQUE,
    provider_id    TEXT REFERENCES providers (id) ON DELETE SET NULL,
    model          TEXT,
    setup_command  TEXT CHECK (length(setup_command) BETWEEN 1 AND 2000),
    created_at     INTEGER NOT NULL,
    last_opened_at INTEGER NOT NULL
) STRICT;

-- What proves a change works, in the order it runs.
CREATE TABLE project_checks (
    id         TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    position   INTEGER NOT NULL CHECK (position >= 0),
    name       TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    command    TEXT NOT NULL CHECK (length(command) BETWEEN 1 AND 2000),
    timeout_s  INTEGER NOT NULL DEFAULT 600 CHECK (timeout_s BETWEEN 1 AND 3600),
    UNIQUE (project_id, position)
) STRICT;

-- Commands the user always allows in one project. The whole command must match, never a prefix.
CREATE TABLE command_rules (
    id         TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    command    TEXT NOT NULL CHECK (length(command) BETWEEN 1 AND 2000),
    created_at INTEGER NOT NULL,
    UNIQUE (project_id, command)
) STRICT;

CREATE TABLE tasks (
    id                  TEXT PRIMARY KEY,
    project_id          TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    -- A follow-up or a retry points at the task it continues.
    parent_id           TEXT REFERENCES tasks (id) ON DELETE SET NULL,
    title               TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    prompt              TEXT NOT NULL CHECK (length(prompt) BETWEEN 1 AND 20000),
    provider_id         TEXT REFERENCES providers (id) ON DELETE SET NULL,
    model               TEXT NOT NULL,
    state               TEXT NOT NULL DEFAULT 'queued' CHECK (state IN
        ('queued', 'running', 'needs_approval', 'completed', 'failed', 'cancelled', 'blocked')),
    -- coalesce: a CHECK that evaluates to NULL would pass.
    terminal_reason     TEXT CHECK (CASE state
        WHEN 'completed' THEN coalesce(terminal_reason IN ('completed_verified', 'completed_partial'), 0)
        WHEN 'failed' THEN coalesce(terminal_reason IN ('approval_rejected', 'approval_expired',
            'verification_failed', 'retries_exhausted', 'internal_error'), 0)
        WHEN 'cancelled' THEN coalesce(terminal_reason = 'cancelled_by_request', 0)
        ELSE terminal_reason IS NULL
    END),
    block_reason        TEXT CHECK (CASE state
        WHEN 'blocked' THEN coalesce(block_reason IN ('provider_auth', 'provider_credit',
            'provider_unavailable', 'budget_reached', 'interrupted', 'setup_failed',
            'workspace_missing'), 0)
        ELSE block_reason IS NULL
    END),
    stage               TEXT CHECK (stage IN ('preparing', 'working', 'checking')),
    summary             TEXT,
    base_commit         TEXT,
    branch              TEXT,
    worktree_path       TEXT,
    token_limit         INTEGER NOT NULL CHECK (token_limit > 0),
    cost_limit_microusd INTEGER CHECK (cost_limit_microusd > 0),
    cancel_requested_at INTEGER,
    -- The engine process working on the task. NULL while nobody holds it.
    runner_id           TEXT,
    heartbeat_at        INTEGER,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    started_at          INTEGER,
    finished_at         INTEGER,
    CHECK ((state IN ('completed', 'failed', 'cancelled')) = (finished_at IS NOT NULL)),
    CHECK ((runner_id IS NULL) = (heartbeat_at IS NULL)),
    CHECK (runner_id IS NULL OR state = 'running')
) STRICT;
CREATE INDEX tasks_project_idx ON tasks (project_id, created_at DESC);
CREATE INDEX tasks_parent_idx ON tasks (parent_id) WHERE parent_id IS NOT NULL;
-- What a runner may claim: new work, and work that was let go at an approval.
CREATE INDEX tasks_claimable_idx ON tasks (created_at)
    WHERE state IN ('queued', 'running') AND runner_id IS NULL;

-- The timeline the user sees, and the audit record. Status changes are events too.
CREATE TABLE task_events (
    task_id TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    seq     INTEGER NOT NULL CHECK (seq >= 1),
    at      INTEGER NOT NULL,
    kind    TEXT NOT NULL,
    actor   TEXT NOT NULL CHECK (actor IN ('user', 'agent', 'system')),
    data    TEXT NOT NULL CHECK (json_valid(data)),
    PRIMARY KEY (task_id, seq)
) STRICT, WITHOUT ROWID;

-- The conversation with the model, in DevFlow's own provider-neutral form. Needed to resume.
CREATE TABLE messages (
    task_id   TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    seq       INTEGER NOT NULL CHECK (seq >= 1),
    role      TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content   TEXT NOT NULL CHECK (json_valid(content)),
    -- Replaced by a later summary: kept for the user, no longer sent.
    compacted INTEGER NOT NULL DEFAULT 0 CHECK (compacted IN (0, 1)),
    at        INTEGER NOT NULL,
    PRIMARY KEY (task_id, seq)
) STRICT;

CREATE TABLE tool_calls (
    id          TEXT PRIMARY KEY,
    task_id     TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    message_seq INTEGER NOT NULL,
    -- The provider's own id for the call, which its result must quote.
    call_id     TEXT NOT NULL,
    tool        TEXT NOT NULL,
    args        TEXT NOT NULL CHECK (json_valid(args)),
    -- 'unknown': the app stopped while it ran, so whether it took effect is not known.
    status      TEXT NOT NULL DEFAULT 'pending' CHECK (status IN
        ('pending', 'running', 'succeeded', 'failed', 'denied', 'unknown')),
    output      TEXT,
    exit_code   INTEGER,
    started_at  INTEGER,
    finished_at INTEGER,
    UNIQUE (task_id, message_seq, call_id),
    FOREIGN KEY (task_id, message_seq) REFERENCES messages (task_id, seq) ON DELETE CASCADE
) STRICT;

CREATE TABLE approvals (
    id           TEXT PRIMARY KEY,
    task_id      TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    tool_call_id TEXT NOT NULL UNIQUE REFERENCES tool_calls (id) ON DELETE CASCADE,
    action       TEXT NOT NULL,
    detail       TEXT NOT NULL,
    requested_at INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL,
    decision     TEXT CHECK (decision IN ('allow_once', 'allow_always', 'decline', 'stop', 'superseded')),
    decided_at   INTEGER,
    expired_at   INTEGER,
    CHECK (expires_at > requested_at),
    CHECK ((decision IS NULL) = (decided_at IS NULL)),
    CHECK (expired_at IS NULL OR decision IS NULL)
) STRICT;
-- One open question per task.
CREATE UNIQUE INDEX approvals_open_idx ON approvals (task_id)
    WHERE decision IS NULL AND expired_at IS NULL;

CREATE TABLE model_calls (
    id                 TEXT PRIMARY KEY,
    task_id            TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    purpose            TEXT NOT NULL CHECK (purpose IN ('work', 'compact')),
    provider_name      TEXT NOT NULL,
    model              TEXT NOT NULL,
    input_tokens       INTEGER NOT NULL CHECK (input_tokens >= 0),
    output_tokens      INTEGER NOT NULL CHECK (output_tokens >= 0),
    cache_read_tokens  INTEGER NOT NULL DEFAULT 0 CHECK (cache_read_tokens >= 0),
    cache_write_tokens INTEGER NOT NULL DEFAULT 0 CHECK (cache_write_tokens >= 0),
    -- NULL when the price is not known. Never zero for "unknown".
    cost_microusd      INTEGER CHECK (cost_microusd >= 0),
    duration_ms        INTEGER NOT NULL CHECK (duration_ms >= 0),
    outcome            TEXT NOT NULL CHECK (outcome IN ('ok', 'error', 'cancelled')),
    error_code         TEXT,
    at                 INTEGER NOT NULL
) STRICT;
CREATE INDEX model_calls_task_idx ON model_calls (task_id);

CREATE TABLE check_runs (
    id          TEXT PRIMARY KEY,
    task_id     TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    round       INTEGER NOT NULL CHECK (round >= 1),
    position    INTEGER NOT NULL CHECK (position >= 0),
    name        TEXT NOT NULL,
    command     TEXT NOT NULL,
    status      TEXT NOT NULL CHECK (status IN ('running', 'passed', 'failed', 'timed_out', 'not_run')),
    exit_code   INTEGER,
    output      TEXT,
    started_at  INTEGER,
    duration_ms INTEGER,
    -- Only an exit code of 0 is a pass.
    CHECK (status <> 'passed' OR coalesce(exit_code = 0, 0)),
    UNIQUE (task_id, round, position)
) STRICT;

-- What the task changed, and what the user did with it. Separate from the task's state.
CREATE TABLE change_sets (
    task_id       TEXT PRIMARY KEY REFERENCES tasks (id) ON DELETE CASCADE,
    head_commit   TEXT NOT NULL,
    files_changed INTEGER NOT NULL CHECK (files_changed >= 0),
    insertions    INTEGER NOT NULL CHECK (insertions >= 0),
    deletions     INTEGER NOT NULL CHECK (deletions >= 0),
    status        TEXT NOT NULL DEFAULT 'open' CHECK (status IN
        ('open', 'applied', 'branch_kept', 'discarded')),
    created_at    INTEGER NOT NULL,
    decided_at    INTEGER,
    CHECK ((status = 'open') = (decided_at IS NULL))
) STRICT;

-- Backstops only: engine/src/task.rs decides which changes are legal.
CREATE TRIGGER tasks_no_reopen BEFORE UPDATE OF state ON tasks
WHEN OLD.state IN ('completed', 'failed', 'cancelled') AND NEW.state <> OLD.state
BEGIN
    SELECT RAISE(ABORT, 'a terminal task is never reopened');
END;

CREATE TRIGGER task_events_append_only BEFORE UPDATE ON task_events
BEGIN
    SELECT RAISE(ABORT, 'task events are append-only');
END;

CREATE TRIGGER approvals_decided_once BEFORE UPDATE OF decision, expired_at ON approvals
WHEN OLD.decision IS NOT NULL OR OLD.expired_at IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'an approval is decided once');
END;
