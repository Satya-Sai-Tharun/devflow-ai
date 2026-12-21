-- Sign-in, sessions and submission idempotency (ADR 0016).

ALTER TABLE users
    ADD COLUMN username           text NOT NULL CHECK (username = lower(username)),
    ADD COLUMN password_hash      text NOT NULL,
    ADD COLUMN failed_login_count integer NOT NULL DEFAULT 0,
    ADD COLUMN locked_until       timestamptz;
CREATE UNIQUE INDEX users_username_idx ON users (username);

CREATE TABLE sessions (
    token_hash   bytea PRIMARY KEY,
    user_id      bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL,
    revoked_at   timestamptz
);
CREATE INDEX sessions_user_idx ON sessions (user_id);

CREATE TABLE idempotency_keys (
    user_id        bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    workspace_id   bigint NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    key            text NOT NULL,
    request_digest bytea NOT NULL,
    task_id        bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    created_at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, workspace_id, key)
);
CREATE INDEX idempotency_keys_task_idx ON idempotency_keys (task_id);
