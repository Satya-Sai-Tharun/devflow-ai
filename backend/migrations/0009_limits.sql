-- Per-task event cap (1000). Status changes and terminal events are exempt, so a capped task can
-- still move and finish; the lifecycle bounds how many of those there can be.
ALTER TABLE task_events ADD CONSTRAINT task_events_cap CHECK (
    seq <= 1000
    OR event_type IN ('task.status_changed', 'task.completed', 'task.failed', 'task.cancelled')
);
-- The submission rate limit counts one owner's recent tasks.
CREATE INDEX tasks_owner_created_idx ON tasks (owner_id, created_at);
