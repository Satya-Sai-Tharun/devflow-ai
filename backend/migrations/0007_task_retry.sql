-- A retry is a new task that points at the failed one. Pruning the source keeps the retry.
ALTER TABLE tasks ADD COLUMN retry_of bigint REFERENCES tasks(id) ON DELETE SET NULL;
CREATE INDEX tasks_retry_of_idx ON tasks (retry_of) WHERE retry_of IS NOT NULL;
