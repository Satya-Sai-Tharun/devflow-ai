-- What the approver is asked to allow, in full (ADR 0009). Model-written content: the API shows
-- it only to who may read the prompt, and prune clears it with the other outputs (ADR 0006).
ALTER TABLE approvals ADD COLUMN detail text CHECK (char_length(detail) <= 140000);
