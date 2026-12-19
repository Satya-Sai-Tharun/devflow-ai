-- One row per model call attempt (ADR 0005): counts and timing, never prompt or reply text.
CREATE TABLE model_calls (
    id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    task_id       bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    attempt_id    bigint REFERENCES task_attempts (id),
    kind          text NOT NULL CHECK (kind IN ('plan', 'execute', 'answer', 'verify')),
    provider      text NOT NULL,
    model         text NOT NULL,
    input_tokens  integer NOT NULL CHECK (input_tokens >= 0),
    output_tokens integer NOT NULL CHECK (output_tokens >= 0),
    duration_ms   integer NOT NULL CHECK (duration_ms >= 0),
    outcome       text NOT NULL CHECK (outcome IN ('ok', 'error', 'timeout', 'invalid', 'over_limit')),
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX model_calls_task_idx ON model_calls (task_id);

-- The final answer is the task's deliverable; prune clears it with the other outputs (ADR 0006).
ALTER TABLE tasks
    ADD COLUMN answer text CHECK (char_length(answer) <= 8000),
    ADD COLUMN answer_truncated boolean NOT NULL DEFAULT false;
