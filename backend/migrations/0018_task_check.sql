-- Verification by executed checks (SR-20): the submitter's Python check and what it printed.
ALTER TABLE tasks
    ADD COLUMN check_script text CHECK (octet_length(check_script) <= 16384),
    ADD COLUMN check_output text CHECK (char_length(check_output) <= 2000);
