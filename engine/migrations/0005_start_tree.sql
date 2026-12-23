-- What the task's copy held when the agent began, so that a task that changed
-- nothing is not counted as verified.
ALTER TABLE tasks ADD COLUMN start_tree TEXT;
