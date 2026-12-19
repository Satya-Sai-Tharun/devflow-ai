-- The stage a running task is in, for progress display (docs/API_CONTRACTS.md section 7).
-- Advisory: it is current state only, not history, and never decides a transition.
ALTER TABLE tasks ADD COLUMN stage text CHECK (stage IN ('planning', 'executing', 'verifying'));
