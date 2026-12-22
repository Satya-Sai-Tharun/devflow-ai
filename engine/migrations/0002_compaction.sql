-- What of a message is sent to the model, when that is no longer all of it. `content` stays as it
-- was, for the user (docs/AGENT_RUNTIME.md, "Conversation size").
ALTER TABLE messages ADD COLUMN sent_as TEXT CHECK (sent_as IS NULL OR json_valid(sent_as));
