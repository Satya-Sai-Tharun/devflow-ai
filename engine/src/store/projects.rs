//! Projects, their checks, and the commands the user always allows in them.

use std::fs;
use std::path::{Path, PathBuf};

use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::providers::{bounded, conflict, failed, invalid, not_found};
use super::{Store, new_id, now_ms};
use crate::error::Error;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS, serde::Deserialize)]
pub struct Project {
    /// Empty for a project that is not saved yet.
    pub id: String,
    pub name: String,
    /// Stored in its canonical form, so that one folder is one project.
    pub path: PathBuf,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub setup_command: Option<String>,
    /// The container image its commands run in. `None` runs them on this computer.
    #[serde(default)]
    pub container_image: Option<String>,
    /// Whether checks and the agent's commands may use the network in the container.
    #[serde(default)]
    pub container_network: bool,
    /// Set by the store.
    pub created_at: i64,
    pub last_opened_at: i64,
    /// What proves a change works, in the order it runs.
    pub checks: Vec<Check>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS, serde::Deserialize)]
pub struct Check {
    pub name: String,
    pub command: String,
    pub timeout_s: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct CommandRule {
    pub id: String,
    pub project_id: String,
    /// The whole command, exactly. Never a prefix or a pattern.
    pub command: String,
    pub created_at: i64,
}

impl Store {
    /// Adds the project when its `id` is empty, and otherwise replaces it and its checks.
    /// Adding a folder that is already a project returns that project unchanged.
    pub async fn save_project(&self, mut project: Project) -> Result<Project, Error> {
        project.container_image = project
            .container_image
            .take()
            .filter(|image| !image.trim().is_empty());
        validate(&project)?;
        project.path = canonical(&project.path)?;
        let path = text(&project.path)?.to_owned();

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        let holder: Option<String> = sqlx::query_scalar("SELECT id FROM projects WHERE path = ?")
            .bind(&path)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?;
        let new = project.id.is_empty();
        match holder {
            Some(id) if new => return load(&mut tx, &id).await,
            Some(id) if id != project.id => {
                return Err(conflict("This folder belongs to another project."));
            }
            _ => {}
        }

        let sql = if new {
            project.id = new_id();
            project.created_at = now_ms();
            project.last_opened_at = project.created_at;
            "INSERT INTO projects (name, path, provider_id, model, setup_command,
                 last_opened_at, created_at, id, container_image,
                 container_network)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) RETURNING created_at"
        } else {
            "UPDATE projects SET name = ?1, path = ?2, provider_id = ?3, model = ?4,
                 setup_command = ?5, last_opened_at = ?6, container_image = ?9,
                 container_network = ?10
             WHERE id = ?8 RETURNING created_at"
        };
        let row = sqlx::query(sql)
            .bind(&project.name)
            .bind(&path)
            .bind(&project.provider_id)
            .bind(&project.model)
            .bind(&project.setup_command)
            .bind(project.last_opened_at)
            .bind(project.created_at)
            .bind(&project.id)
            .bind(&project.container_image)
            .bind(project.container_network)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| match error.as_database_error() {
                Some(db) if db.is_foreign_key_violation() => {
                    invalid("provider_id", "That provider does not exist.")
                }
                _ => failed(error),
            })?
            .ok_or_else(|| not_found("project"))?;
        project.created_at = row.try_get(0).map_err(failed)?;

        sqlx::query("DELETE FROM project_checks WHERE project_id = ?")
            .bind(&project.id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        for (position, check) in project.checks.iter().enumerate() {
            sqlx::query(
                "INSERT INTO project_checks (id, project_id, position, name, command, timeout_s)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(new_id())
            .bind(&project.id)
            .bind(position as i64)
            .bind(&check.name)
            .bind(&check.command)
            .bind(check.timeout_s)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        }
        tx.commit().await.map_err(failed)?;
        Ok(project)
    }

    /// All projects, the last opened first.
    pub async fn projects(&self) -> Result<Vec<Project>, Error> {
        // One transaction, so that no project disappears between the list and its checks.
        let mut tx = self.pool.begin().await.map_err(failed)?;
        let ids: Vec<String> =
            sqlx::query_scalar("SELECT id FROM projects ORDER BY last_opened_at DESC, id DESC")
                .fetch_all(&mut *tx)
                .await
                .map_err(failed)?;
        // ponytail: one query per project; join when someone has hundreds of projects.
        let mut projects = Vec::with_capacity(ids.len());
        for id in ids {
            projects.push(load(&mut tx, &id).await?);
        }
        Ok(projects)
    }

    pub async fn project(&self, id: &str) -> Result<Project, Error> {
        let mut tx = self.pool.begin().await.map_err(failed)?;
        load(&mut tx, id).await
    }

    /// Its checks, rules and tasks go with it. The folder on disk is not touched.
    pub async fn delete_project(&self, id: &str) -> Result<(), Error> {
        let done = sqlx::query("DELETE FROM projects WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failed)?;
        if done.rows_affected() == 0 {
            return Err(not_found("project"));
        }
        self.forget_deleted().await
    }

    /// Saves the exact command. Saving it again returns the rule that is there.
    pub async fn add_rule(&self, project_id: &str, command: &str) -> Result<CommandRule, Error> {
        bounded("command", command, 2000)?;
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        sqlx::query(
            "INSERT INTO command_rules (id, project_id, command, created_at) VALUES (?, ?, ?, ?)
             ON CONFLICT (project_id, command) DO NOTHING",
        )
        .bind(new_id())
        .bind(project_id)
        .bind(command)
        .bind(now_ms())
        .execute(&mut *tx)
        .await
        .map_err(|error| match error.as_database_error() {
            Some(db) if db.is_foreign_key_violation() => not_found("project"),
            _ => failed(error),
        })?;
        let row = sqlx::query("SELECT * FROM command_rules WHERE project_id = ? AND command = ?")
            .bind(project_id)
            .bind(command)
            .fetch_one(&mut *tx)
            .await
            .map_err(failed)?;
        let rule = rule(&row)?;
        tx.commit().await.map_err(failed)?;
        Ok(rule)
    }

    /// The project's rules, oldest first.
    pub async fn rules(&self, project_id: &str) -> Result<Vec<CommandRule>, Error> {
        sqlx::query("SELECT * FROM command_rules WHERE project_id = ? ORDER BY created_at, id")
            .bind(project_id)
            .fetch_all(&self.pool)
            .await
            .map_err(failed)?
            .iter()
            .map(rule)
            .collect()
    }

    pub async fn delete_rule(&self, id: &str) -> Result<(), Error> {
        let done = sqlx::query("DELETE FROM command_rules WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failed)?;
        if done.rows_affected() == 0 {
            return Err(not_found("rule"));
        }
        Ok(())
    }
}

fn validate(project: &Project) -> Result<(), Error> {
    bounded("name", &project.name, 100)?;
    if let Some(command) = &project.setup_command {
        bounded("setup_command", command, 2000)?;
    }
    if let Some(image) = &project.container_image {
        bounded("container_image", image, 200)?;
        // It becomes one argument of the container program, never an option.
        if image.starts_with('-') || image.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(invalid(
                "container_image",
                "An image name has no spaces and does not start with -.",
            ));
        }
    }
    for check in &project.checks {
        bounded("check name", &check.name, 100)?;
        bounded("check command", &check.command, 2000)?;
        if !(1..=3600).contains(&check.timeout_s) {
            return Err(invalid(
                "check timeout",
                "A check's time limit is 1 to 3600 seconds.",
            ));
        }
    }
    Ok(())
}

/// The folder's one name: links, `.`, `..` and, on Windows, letter case are resolved.
fn canonical(path: &Path) -> Result<PathBuf, Error> {
    let refused = || invalid("path", "That folder does not exist.");
    let full = fs::canonicalize(path).map_err(|_| refused())?;
    if !full.is_dir() {
        return Err(refused());
    }
    // Windows answers `\\?\C:\...`, which Git and command shells do not take.
    let full = text(&full)?;
    Ok(match full.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => PathBuf::from(format!(r"\\{share}")),
            None => PathBuf::from(rest),
        },
        None => PathBuf::from(full),
    })
}

fn text(path: &Path) -> Result<&str, Error> {
    path.to_str()
        .ok_or_else(|| invalid("path", "The folder's name is not valid Unicode."))
}

async fn load(db: &mut SqliteConnection, id: &str) -> Result<Project, Error> {
    let row = sqlx::query("SELECT * FROM projects WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await
        .map_err(failed)?
        .ok_or_else(|| not_found("project"))?;
    let checks = sqlx::query(
        "SELECT name, command, timeout_s FROM project_checks WHERE project_id = ? ORDER BY position",
    )
    .bind(id)
    .fetch_all(db)
    .await
    .map_err(failed)?
    .iter()
    .map(|row| {
        Ok(Check {
            name: row.try_get("name").map_err(failed)?,
            command: row.try_get("command").map_err(failed)?,
            timeout_s: row.try_get("timeout_s").map_err(failed)?,
        })
    })
    .collect::<Result<_, Error>>()?;
    Ok(Project {
        id: row.try_get("id").map_err(failed)?,
        name: row.try_get("name").map_err(failed)?,
        path: row.try_get::<String, _>("path").map_err(failed)?.into(),
        provider_id: row.try_get("provider_id").map_err(failed)?,
        model: row.try_get("model").map_err(failed)?,
        setup_command: row.try_get("setup_command").map_err(failed)?,
        container_image: row.try_get("container_image").map_err(failed)?,
        container_network: row.try_get("container_network").map_err(failed)?,
        created_at: row.try_get("created_at").map_err(failed)?,
        last_opened_at: row.try_get("last_opened_at").map_err(failed)?,
        checks,
    })
}

fn rule(row: &SqliteRow) -> Result<CommandRule, Error> {
    Ok(CommandRule {
        id: row.try_get("id").map_err(failed)?,
        project_id: row.try_get("project_id").map_err(failed)?,
        command: row.try_get("command").map_err(failed)?,
        created_at: row.try_get("created_at").map_err(failed)?,
    })
}
