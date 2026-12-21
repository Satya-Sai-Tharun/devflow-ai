//! Text files a person uploads to their workspace, which its tasks may search.
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::extract::JsonBody;
use crate::schema::{ErrorReply, FileList, WorkspaceFile};
use crate::tasks::{parse, public};

const FILE_BYTES: usize = 1024 * 1024;
const WORKSPACE_FILES: i64 = 100;
const WORKSPACE_BYTES: i64 = 20 * 1024 * 1024;
const NAME_CHARS: usize = 200;
const CHUNK_CHARS: usize = 2_000;
/// The content limit once JSON has escaped every byte of it.
pub(crate) const BODY_LIMIT: usize = 6 * FILE_BYTES + 64 * 1024;

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewFile {
    /// Uploading a name again replaces that file.
    name: String,
    content: String,
}

/// The caller's workspace and role: the one their tasks go to.
async fn membership(conn: &mut PgConnection, user: i64) -> Result<(i64, String), ApiError> {
    sqlx::query_as(
        "SELECT workspace_id, role FROM workspace_members WHERE user_id = $1 \
         ORDER BY created_at, workspace_id LIMIT 1",
    )
    .bind(user)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::FORBIDDEN)
}

/// Characters that hide or reorder a name where it is shown.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// Whole lines up to `CHUNK_CHARS` each, with the number of the first; a longer line is split.
fn chunks(content: &str) -> Vec<(i32, String)> {
    let mut chunks = Vec::new();
    let (mut body, mut size, mut first) = (String::new(), 0, 1);
    for (number, line) in content.split_inclusive('\n').enumerate() {
        let number = i32::try_from(number + 1).unwrap_or(i32::MAX);
        let chars: Vec<char> = line.chars().collect();
        for piece in chars.chunks(CHUNK_CHARS) {
            if size + piece.len() > CHUNK_CHARS && size > 0 {
                chunks.push((first, std::mem::take(&mut body)));
                size = 0;
            }
            if size == 0 {
                first = number;
            }
            body.extend(piece);
            size += piece.len();
        }
    }
    if size > 0 {
        chunks.push((first, body));
    }
    chunks
}

async fn audit(
    conn: &mut PgConnection,
    user: i64,
    action: &'static str,
    file: i64,
    payload: serde_json::Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, outcome, payload) \
         VALUES ('user', $1, $2, 'file', $3, 'success', $4)",
    )
    .bind(user)
    .bind(action)
    .bind(file)
    .bind(sqlx::types::Json(payload))
    .execute(conn)
    .await?;
    Ok(())
}

#[utoipa::path(
    post, operation_id = "upload_file", path = "/api/v1/files", summary = "Upload or replace a text file",
    request_body = NewFile,
    responses((status = 201, body = WorkspaceFile, description = "Stored"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn upload(
    principal: Principal,
    State(pool): State<PgPool>,
    JsonBody(new): JsonBody<NewFile>,
) -> Result<(StatusCode, Json<WorkspaceFile>), ApiError> {
    let chars = new.name.chars().count();
    if new.name.trim().is_empty() || chars > NAME_CHARS || new.name.chars().any(hidden) {
        return Err(ApiError::invalid(
            "name must be 1 to 200 visible characters.",
        ));
    }
    if new.content.is_empty() || new.content.len() > FILE_BYTES || new.content.contains('\0') {
        return Err(ApiError::invalid(
            "content must be text of 1 byte to 1 MiB without NUL.",
        ));
    }
    let size = i32::try_from(new.content.len()).map_err(|_| ApiError::INTERNAL)?;

    let mut tx = pool.begin().await?;
    let (workspace, role) = membership(&mut tx, principal.user_id).await?;
    if role == "viewer" {
        return Err(ApiError::FORBIDDEN);
    }
    // One upload at a time per workspace, so two cannot both pass the limits.
    sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(workspace)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM workspace_files WHERE workspace_id = $1 AND name = $2")
        .bind(workspace)
        .bind(&new.name)
        .execute(&mut *tx)
        .await?;
    let (files, bytes): (i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(size_bytes), 0)::bigint FROM workspace_files WHERE workspace_id = $1",
    )
    .bind(workspace)
    .fetch_one(&mut *tx)
    .await?;
    if files >= WORKSPACE_FILES || bytes + i64::from(size) > WORKSPACE_BYTES {
        return Err(ApiError::invalid(
            "The workspace holds at most 100 files and 20 MiB.",
        ));
    }

    let public_id = Uuid::now_v7();
    let (row, created_at): (i64, String) = sqlx::query_as(
        "INSERT INTO workspace_files (public_id, workspace_id, uploaded_by, name, size_bytes, sha256) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         RETURNING id, to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')",
    )
    .bind(public_id)
    .bind(workspace)
    .bind(principal.user_id)
    .bind(&new.name)
    .bind(size)
    .bind(Sha256::digest(new.content.as_bytes()).as_slice())
    .fetch_one(&mut *tx)
    .await?;
    let (firsts, bodies): (Vec<i32>, Vec<String>) = chunks(&new.content).into_iter().unzip();
    sqlx::query(
        "INSERT INTO file_chunks (file_id, ordinal, first_line, body) \
         SELECT $1, c.ordinal, c.first_line, c.body \
         FROM unnest($2::int[], $3::text[]) WITH ORDINALITY AS c (first_line, body, ordinal)",
    )
    .bind(row)
    .bind(firsts)
    .bind(bodies)
    .execute(&mut *tx)
    .await?;
    let id = public("file_", public_id);
    let payload = json!({"file_id": id, "size_bytes": size});
    audit(&mut tx, principal.user_id, "file.uploaded", row, payload).await?;
    tx.commit().await?;

    let body = WorkspaceFile {
        file_id: id,
        name: new.name,
        size_bytes: size,
        created_at,
    };
    Ok((StatusCode::CREATED, Json(body)))
}

#[utoipa::path(
    get, operation_id = "list_files", path = "/api/v1/files", summary = "List the workspace's files by name",
    responses((status = 200, body = FileList, description = "Without their content"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn list(
    principal: Principal,
    State(pool): State<PgPool>,
) -> Result<Json<FileList>, ApiError> {
    let mut conn = pool.acquire().await?;
    let (workspace, _) = membership(&mut conn, principal.user_id).await?;
    let rows: Vec<(Uuid, String, i32, String)> = sqlx::query_as(
        "SELECT public_id, name, size_bytes, \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         FROM workspace_files WHERE workspace_id = $1 ORDER BY name",
    )
    .bind(workspace)
    .fetch_all(&mut *conn)
    .await?;
    let items = rows
        .into_iter()
        .map(|(id, name, size_bytes, created_at)| WorkspaceFile {
            file_id: public("file_", id),
            name,
            size_bytes,
            created_at,
        })
        .collect();
    Ok(Json(FileList { items }))
}

#[utoipa::path(
    delete, operation_id = "delete_file", path = "/api/v1/files/{file_id}", summary = "Delete a file",
    params(("file_id" = String, Path)),
    responses((status = 204, description = "Deleted"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn delete(
    principal: Principal,
    State(pool): State<PgPool>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let public_id = parse(&id, "file_").ok_or(ApiError::NOT_FOUND)?;
    let mut tx = pool.begin().await?;
    let (workspace, role) = membership(&mut tx, principal.user_id).await?;
    if role == "viewer" {
        return Err(ApiError::FORBIDDEN);
    }
    let row: i64 = sqlx::query_scalar(
        "DELETE FROM workspace_files WHERE public_id = $1 AND workspace_id = $2 RETURNING id",
    )
    .bind(public_id)
    .bind(workspace)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NOT_FOUND)?;
    audit(
        &mut tx,
        principal.user_id,
        "file.deleted",
        row,
        json!({"file_id": id}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_keep_whole_lines_and_their_numbers() {
        let long = "x".repeat(1_500);
        let content = format!("{long}\n{long}\nshort\n{}", "é".repeat(4_100));
        let found = chunks(&content);
        assert_eq!(
            found.iter().map(|(line, _)| *line).collect::<Vec<_>>(),
            [1, 2, 4, 4, 4]
        );
        assert!(found.iter().all(|(_, body)| body.chars().count() <= 2_000));
        let joined: String = found.into_iter().map(|(_, body)| body).collect();
        assert_eq!(joined, content);
    }
}
