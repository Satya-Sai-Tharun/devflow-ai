-- Uploaded text files and their searchable chunks (docs/superpowers/specs/2026-12-21-retrieval-design.md).
CREATE TABLE workspace_files (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    public_id    uuid NOT NULL UNIQUE,
    workspace_id bigint NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    uploaded_by  bigint NOT NULL REFERENCES users (id),
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    size_bytes   integer NOT NULL CHECK (size_bytes BETWEEN 1 AND 1048576),
    sha256       bytea NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (workspace_id, name)
);

CREATE TABLE file_chunks (
    file_id    bigint NOT NULL REFERENCES workspace_files (id) ON DELETE CASCADE,
    ordinal    integer NOT NULL,
    first_line integer NOT NULL,
    body       text NOT NULL,
    -- 'simple': no stemming or stop words, so code and any language match as written.
    search     tsvector NOT NULL GENERATED ALWAYS AS (to_tsvector('simple', body)) STORED,
    PRIMARY KEY (file_id, ordinal)
);
CREATE INDEX file_chunks_search ON file_chunks USING gin (search);
