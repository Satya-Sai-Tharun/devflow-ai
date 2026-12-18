-- Cancel and approval endpoints (docs/API_CONTRACTS.md sections 5 and 6).
-- No gate has been created yet, so a NOT NULL column without a default is safe.
ALTER TABLE approvals ADD COLUMN public_id uuid NOT NULL UNIQUE;

-- A gate whose task is cancelled is withdrawn, so expiry never picks it up.
ALTER TABLE approvals DROP CONSTRAINT approvals_decision_check;
ALTER TABLE approvals ADD CONSTRAINT approvals_decision_check
    CHECK (decision IN ('approved', 'rejected', 'superseded'));
