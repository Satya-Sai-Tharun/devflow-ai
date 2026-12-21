-- Milestone 2 core tables (docs/DATABASE.md section 3).
-- public_id has no default: PostgreSQL 17 has no uuidv7(), so the application supplies it (ADR 0008).

CREATE TABLE users (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    public_id    uuid NOT NULL UNIQUE,
    display_name text NOT NULL,
    is_active    boolean NOT NULL DEFAULT true,
    created_at   timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE workspaces (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    public_id  uuid NOT NULL UNIQUE,
    name       text NOT NULL,
    owner_id   bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE workspace_members (
    workspace_id bigint NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    user_id      bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role         text NOT NULL CHECK (role IN ('owner', 'member', 'viewer')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, user_id)
);

CREATE TABLE tasks (
    id                  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    public_id           uuid NOT NULL UNIQUE,
    workspace_id        bigint NOT NULL REFERENCES workspaces (id),
    owner_id            bigint NOT NULL REFERENCES users (id),
    title               text CHECK (char_length(title) <= 200),
    description         text,
    request_payload_ref text,
    request_digest      text,
    state               text NOT NULL CHECK (state IN
        ('queued', 'running', 'needs_approval', 'completed', 'failed', 'cancelled', 'blocked')),
    -- coalesce: a CHECK that evaluates to NULL would pass.
    terminal_reason     text CHECK (CASE state
        WHEN 'completed' THEN coalesce(terminal_reason IN ('completed_verified', 'completed_partial'), false)
        WHEN 'failed' THEN coalesce(terminal_reason IN ('approval_rejected', 'approval_expired',
            'verification_failed', 'retries_exhausted', 'budget_exhausted', 'policy_denied', 'internal_error'), false)
        WHEN 'cancelled' THEN coalesce(terminal_reason = 'cancelled_by_request', false)
        ELSE terminal_reason IS NULL
    END),
    is_terminal         boolean NOT NULL GENERATED ALWAYS AS (state IN ('completed', 'failed', 'cancelled')) STORED,
    state_changed_at    timestamptz NOT NULL DEFAULT now(),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    started_at          timestamptz,
    finished_at         timestamptz,
    attempt_count       integer NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    current_attempt_id  bigint,
    version             bigint NOT NULL DEFAULT 0,
    cancel_requested_at timestamptz,
    cancel_requested_by bigint REFERENCES users (id),
    correlation_id      text,
    last_error_code     text,
    CHECK ((state IN ('completed', 'failed', 'cancelled')) = (finished_at IS NOT NULL))
);
CREATE INDEX tasks_workspace_created_idx ON tasks (workspace_id, created_at DESC, id DESC);

CREATE TABLE task_attempts (
    id             bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    task_id        bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    attempt_number integer NOT NULL CHECK (attempt_number >= 1),
    started_at     timestamptz NOT NULL DEFAULT now(),
    ended_at       timestamptz,
    outcome        text CHECK (outcome IN ('succeeded', 'failed', 'cancelled', 'abandoned')),
    error_class    text CHECK (error_class IN ('transient', 'permanent', 'policy', 'timeout', 'budget', 'cancelled')),
    error_code     text,
    worker_id      text,
    checkpoint_ref text,
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (task_id, attempt_number)
);
CREATE UNIQUE INDEX task_attempts_one_in_flight_idx ON task_attempts (task_id) WHERE ended_at IS NULL;

ALTER TABLE tasks ADD CONSTRAINT tasks_current_attempt_fk
    FOREIGN KEY (current_attempt_id) REFERENCES task_attempts (id);

CREATE TABLE task_transitions (
    id             bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    task_id        bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    attempt_id     bigint REFERENCES task_attempts (id),
    from_state     text CHECK (from_state IN
        ('queued', 'running', 'needs_approval', 'completed', 'failed', 'cancelled', 'blocked')),
    to_state       text NOT NULL CHECK (to_state IN
        ('queued', 'running', 'needs_approval', 'completed', 'failed', 'cancelled', 'blocked')),
    actor_type     text NOT NULL CHECK (actor_type IN ('user', 'system', 'worker')),
    actor_id       bigint REFERENCES users (id),
    actor_label    text,
    reason         text,
    occurred_at    timestamptz NOT NULL DEFAULT now(),
    correlation_id text,
    metadata       jsonb,
    CHECK (from_state IS NOT NULL OR to_state = 'queued')
);
CREATE INDEX task_transitions_task_idx ON task_transitions (task_id, id);

CREATE TABLE task_steps (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    task_id         bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    attempt_id      bigint NOT NULL REFERENCES task_attempts (id),
    step_key        text NOT NULL,
    idempotency_key text NOT NULL UNIQUE,
    status          text NOT NULL CHECK (status IN ('pending', 'running', 'succeeded', 'failed', 'skipped')),
    inputs_digest   text NOT NULL,
    outputs_ref     text,
    outputs_summary jsonb,
    started_at      timestamptz,
    finished_at     timestamptz,
    duration_ms     integer,
    error_code      text,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (attempt_id, step_key)
);
CREATE INDEX task_steps_task_idx ON task_steps (task_id);

CREATE TABLE approvals (
    id                bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    task_id           bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    attempt_id        bigint REFERENCES task_attempts (id),
    requested_action  text NOT NULL,
    requested_scope   jsonb NOT NULL,
    requested_by_type text NOT NULL CHECK (requested_by_type IN ('user', 'system', 'worker')),
    requested_by      bigint REFERENCES users (id),
    requested_at      timestamptz NOT NULL DEFAULT now(),
    expires_at        timestamptz NOT NULL,
    decision          text CHECK (decision IN ('approved', 'rejected')),
    decided_by        bigint REFERENCES users (id),
    decided_at        timestamptz,
    decision_reason   text,
    expired_at        timestamptz,
    correlation_id    text,
    CHECK ((decision IS NULL) = (decided_by IS NULL) AND (decision IS NULL) = (decided_at IS NULL)),
    CHECK (expired_at IS NULL OR decision IS NULL)
);
CREATE INDEX approvals_task_idx ON approvals (task_id);
CREATE INDEX approvals_pending_idx ON approvals (expires_at) WHERE decision IS NULL AND expired_at IS NULL;

-- task_id is not a foreign key: the audit fact outlives an erased task (ADR 0006).
CREATE TABLE audit_events (
    id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    occurred_at      timestamptz NOT NULL DEFAULT now(),
    actor_type       text NOT NULL CHECK (actor_type IN ('user', 'system', 'worker', 'tool')),
    actor_id         bigint REFERENCES users (id),
    action           text NOT NULL,
    target_type      text NOT NULL,
    target_id        bigint,
    task_id          bigint,
    correlation_id   text,
    outcome          text NOT NULL CHECK (outcome IN ('success', 'denied', 'error')),
    payload          jsonb,
    payload_redacted boolean NOT NULL DEFAULT true
);
CREATE INDEX audit_events_task_idx ON audit_events (task_id, id);

CREATE TABLE task_events (
    id             bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    task_id        bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    seq            bigint NOT NULL CHECK (seq >= 1),
    -- Progress events are never stored (ADR 0015).
    event_type     text NOT NULL CHECK (event_type <> 'task.progress'),
    schema_version smallint NOT NULL DEFAULT 1,
    occurred_at    timestamptz NOT NULL DEFAULT now(),
    attempt        integer,
    stage          text,
    actor          text NOT NULL,
    from_state     text,
    to_state       text,
    reason         text,
    correlation_id text,
    payload        jsonb,
    UNIQUE (task_id, seq)
);

CREATE TABLE outbox (
    id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    task_id          bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    intent_type      text NOT NULL CHECK (intent_type IN ('dispatch', 'cancel', 'resume')),
    status           text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'claimed', 'delivered', 'dead_letter')),
    created_at       timestamptz NOT NULL DEFAULT now(),
    next_attempt_at  timestamptz NOT NULL DEFAULT now(),
    attempt_count    smallint NOT NULL DEFAULT 0,
    max_attempts     smallint NOT NULL CHECK (max_attempts >= 1),
    claimed_at       timestamptz,
    lease_owner      text,
    lease_expires_at timestamptz,
    delivered_at     timestamptz,
    dead_lettered_at timestamptz,
    last_error_code  text,
    payload_hint     jsonb,
    CHECK (status <> 'claimed' OR (lease_owner IS NOT NULL AND lease_expires_at IS NOT NULL)),
    CHECK (status <> 'dead_letter' OR dead_lettered_at IS NOT NULL)
);
CREATE INDEX outbox_pending_idx ON outbox (next_attempt_at) WHERE status = 'pending';
CREATE INDEX outbox_lease_idx ON outbox (lease_expires_at) WHERE status = 'claimed';

-- Backstops only: backend/src/task.rs decides which transitions are legal.
CREATE FUNCTION reject_history_update() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'append-only table: % cannot be updated', TG_TABLE_NAME
        USING ERRCODE = 'restrict_violation';
END;
$$;
CREATE TRIGGER task_transitions_append_only BEFORE UPDATE ON task_transitions
    FOR EACH ROW EXECUTE FUNCTION reject_history_update();
CREATE TRIGGER task_events_append_only BEFORE UPDATE ON task_events
    FOR EACH ROW EXECUTE FUNCTION reject_history_update();
CREATE TRIGGER audit_events_append_only BEFORE UPDATE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION reject_history_update();

CREATE FUNCTION reject_reopening() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'a terminal task is never reopened' USING ERRCODE = 'restrict_violation';
END;
$$;
CREATE TRIGGER tasks_no_reopen BEFORE UPDATE ON tasks
    FOR EACH ROW WHEN (OLD.state IN ('completed', 'failed', 'cancelled') AND NEW.state <> OLD.state)
    EXECUTE FUNCTION reject_reopening();
