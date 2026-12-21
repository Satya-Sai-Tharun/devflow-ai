# Retrieval over uploaded files

**Date:** 2026-12-21 · **Milestone:** 8 · **Status:** approved by the owner and built on 2026-12-21

## Goal

A person uploads text files to their workspace; a task can search them and use what it finds.
Retrieved text is data and grants nothing.

Not goals: PDF or other binary formats, embeddings, repositories or folder sync, sharing files
across workspaces, downloading files back, searching the web.

## Approaches

- Search: **PostgreSQL full-text search (owner-chosen)**, or embeddings with pgvector.
- Use: **a tool the model calls (owner-chosen)**, or passages added to every step.
- Formats: **UTF-8 text only (owner-chosen)**, or also PDF.
- Where the search runs: **in the worker, which already reads the database (proposed)**, or in the
  runner, which would need database access it does not have today.

## Data

`workspace_files` (workspace, uploader, name, size, digest, time) and `file_chunks` (file, order,
first line, text, `tsvector` with the `simple` configuration, GIN index). A chunk is whole lines up
to about 2,000 characters. Uploading a name again replaces the file.

Limits: 1 MiB per file, 100 files and 20 MiB per workspace, valid UTF-8 without NUL, a printable
name of at most 200 characters.

## Parts

- **API:** `GET /api/v1/files`, `POST /api/v1/files` with `{"name", "content"}` (JSON, so the existing media-type check and
  desktop shell apply unchanged),
  `DELETE /api/v1/files/{file_id}`. The caller's workspace, as for tasks. Upload and delete need
  the `write` scope and a role above viewer. Each writes an audit row without content.
- **Web and CLI:** a Files page (list, upload, delete); `devflow files`, `devflow upload PATH`,
  `devflow remove-file ID`.
- **Tool:** `search_files(query)`, offered only when the task's workspace has files, with or
  without the sandbox runner. The workspace comes from the task row, never from the model. No
  approval. It returns at most 5 chunks and 16 KiB, each with file name and first line, wrapped as
  untrusted data. Any of the query's words matches; better matches come first. It counts against
  the tool limits and writes the usual audit row with a digest of the query.

## Deletion

Deleting a file removes its chunks at once; a finished task may still quote it until that task is
pruned or erased. `erase user` also deletes the files that user uploaded, in shared workspaces too,
as it does their tasks. Workspace removal cascades.

## Retention

`prune` never deletes uploaded files by age (owner decision, 2026-12-21).

## Evaluation

A fixed set of files and questions under `agent/tests/`: the right file must be in the top 5. The
test reports how many are and the slowest search.

## Tests

Limits and each refusal; another workspace's files are never listed, deleted or found; a viewer and
a read token cannot write; replaced and deleted text is not found again; a file that instructs the
agent changes no permission; and erase.
