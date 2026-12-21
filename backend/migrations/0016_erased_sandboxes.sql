-- Sandboxes of erased tasks. The task row is gone, so the worker needs the id from here to
-- remove the container; it then deletes the row.
CREATE TABLE erased_sandboxes (
    public_id uuid PRIMARY KEY,
    erased_at timestamptz NOT NULL DEFAULT now()
);
