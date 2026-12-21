-- An erasure removes what a person typed from events (ADR 0006); every other update stays refused.
-- The setting guards against mistakes, not against a database owner.
CREATE FUNCTION reject_event_update() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF current_setting('devflow.erasure', true) = 'on' THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'append-only table: % cannot be updated', TG_TABLE_NAME
        USING ERRCODE = 'restrict_violation';
END;
$$;
DROP TRIGGER task_events_append_only ON task_events;
CREATE TRIGGER task_events_append_only BEFORE UPDATE ON task_events
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();
