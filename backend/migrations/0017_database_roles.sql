-- Limited roles for the API and the worker (SR-22). They cannot sign in until `devflow-api
-- migrate` gives them a password. Roles belong to the whole server, so another database may
-- have created them already, or be creating them now.
DO $$
DECLARE
    role text;
BEGIN
    FOREACH role IN ARRAY ARRAY['devflow_api', 'devflow_worker'] LOOP
        BEGIN
            EXECUTE format('CREATE ROLE %I NOLOGIN', role);
        EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
        END;
    END LOOP;
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO devflow_api, devflow_worker', current_schema());
END $$;

-- A table added later is granted in its own migration. Neither role may
-- update or delete audit_events. `SELECT ... FOR UPDATE` needs the UPDATE right.

-- The API.
GRANT SELECT ON workspace_members TO devflow_api;
GRANT SELECT, UPDATE ON users, workspaces, approvals, task_attempts TO devflow_api;
GRANT SELECT, INSERT ON task_transitions, idempotency_keys, file_chunks TO devflow_api;
GRANT SELECT, INSERT ON task_events TO devflow_api;
GRANT SELECT, INSERT, UPDATE ON tasks, sessions, personal_access_tokens TO devflow_api;
GRANT SELECT, INSERT, UPDATE, DELETE ON outbox, native_codes TO devflow_api;
GRANT SELECT, INSERT, DELETE ON workspace_files TO devflow_api;
GRANT INSERT ON audit_events TO devflow_api;

-- The worker.
GRANT SELECT ON checkpoint_migrations, workspace_files, file_chunks TO devflow_worker;
GRANT SELECT, INSERT ON task_transitions, model_calls TO devflow_worker;
GRANT SELECT, INSERT ON task_events TO devflow_worker;
GRANT SELECT, INSERT, UPDATE ON tasks, task_attempts, approvals, outbox TO devflow_worker;
GRANT SELECT, INSERT, UPDATE, DELETE ON checkpoints, checkpoint_blobs, checkpoint_writes TO devflow_worker;
GRANT SELECT, DELETE ON erased_sandboxes TO devflow_worker;
GRANT INSERT ON audit_events TO devflow_worker;

-- The API's readiness check reads it. Tools that run these files by hand have no such table.
DO $$
BEGIN
    IF to_regclass('_sqlx_migrations') IS NOT NULL THEN
        GRANT SELECT ON _sqlx_migrations TO devflow_api;
    END IF;
END $$;
