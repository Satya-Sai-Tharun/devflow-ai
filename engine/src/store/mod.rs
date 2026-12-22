//! The database (docs/DATABASE.md, ADR 0020).

pub mod projects;
pub mod providers;
pub mod settings;

use std::fs::{self, File, TryLockError};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sqlx::Connection;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePool, SqlitePoolOptions,
    SqliteSynchronous,
};

use crate::error::{Error, ErrorCode};
use crate::paths::DataDir;

mod approvals;
mod changes;
mod checks;
mod events;
mod follow;
pub(crate) mod messages;
mod tasks;

pub use approvals::Approval;
pub use changes::{ChangeSet, ChangeStatus};
pub use checks::CheckRun;
pub use events::{Actor, Event, EventKind, PlanStep, Stage};
pub use tasks::{NewTask, Task};

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
const BACKUPS_KEPT: usize = 3;
const LOCK_WAIT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    /// Opens the database, creating or migrating it first.
    pub async fn open(dir: &DataDir) -> Result<Store, Error> {
        // Two processes must not migrate one file at once. Released when `_lock` is dropped.
        let _lock = lock(dir).await?;
        back_up_if_pending(dir).await?;

        let options = SqliteConnectOptions::new()
            .filename(dir.database())
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            // Deleted text is overwritten, not only unlinked.
            .pragma("secure_delete", "ON")
            .busy_timeout(Duration::from_millis(5000));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .map_err(|_| unusable())?;
        MIGRATOR.run(&pool).await.map_err(|_| unusable())?;
        Ok(Store { pool })
    }

    /// Empties the write-ahead log, which still holds what was just deleted. A
    /// reader can hold it back; the next deletion tries again.
    pub(crate) async fn forget_deleted(&self) -> Result<(), Error> {
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(&self.pool)
            .await
            .map_err(providers::failed)?;
        Ok(())
    }

    /// Waits for the connections to close.
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

/// Unix time in milliseconds.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// A new UUIDv7. Later ones sort after earlier ones.
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn unusable() -> Error {
    Error::internal("The database could not be opened. The file was not replaced.")
}

async fn lock(dir: &DataDir) -> Result<File, Error> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.lock_file())
        .map_err(|_| unusable())?;
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(TryLockError::WouldBlock) => {
                return Err(Error {
                    code: ErrorCode::Conflict,
                    message: "Another DevFlow process is still opening the database.".into(),
                    detail: None,
                });
            }
            Err(TryLockError::Error(_)) => return Err(unusable()),
        }
    }
}

/// Looks at an existing database without changing it: refuses a newer one, and copies it
/// if a migration is pending.
async fn back_up_if_pending(dir: &DataDir) -> Result<(), Error> {
    if fs::metadata(dir.database()).map_or(true, |m| m.len() == 0) {
        return Ok(());
    }
    let options = SqliteConnectOptions::new()
        .filename(dir.database())
        .read_only(true)
        .busy_timeout(Duration::from_millis(5000));
    let mut db = SqliteConnection::connect_with(&options)
        .await
        .map_err(|_| unusable())?;

    let version = version(&mut db).await.map_err(|_| unusable())?;
    let known = MIGRATOR.iter().map(|m| m.version).max().unwrap_or(0);
    let result = if version > known {
        Err(Error {
            code: ErrorCode::DatabaseNewer,
            message: "This app is older than its data. Update DevFlow.".into(),
            detail: None,
        })
    } else if version < known {
        back_up(&mut db, dir, version).await
    } else {
        Ok(())
    };
    db.close().await.map_err(|_| unusable())?;
    result
}

/// The newest applied migration, or 0.
async fn version(db: &mut SqliteConnection) -> Result<i64, sqlx::Error> {
    let table: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE name = '_sqlx_migrations'")
            .fetch_one(&mut *db)
            .await?;
    if table == 0 {
        return Ok(0);
    }
    sqlx::query_scalar("SELECT coalesce(max(version), 0) FROM _sqlx_migrations")
        .fetch_one(db)
        .await
}

/// Writes `backups/devflow-<version>.db` and removes all but the newest copies.
async fn back_up(db: &mut SqliteConnection, dir: &DataDir, version: i64) -> Result<(), Error> {
    let failed = || Error::internal("The database could not be backed up, so it was not changed.");
    let target = dir.backups().join(format!("devflow-{version}.db"));
    // Written under another name, so that a full disk never leaves half a backup.
    let partial = target.with_extension("partial");
    let _ = fs::remove_file(&partial);
    // VACUUM INTO includes what is still in the WAL, which a file copy would miss.
    sqlx::query("VACUUM INTO ?")
        .bind(partial.to_str().ok_or_else(failed)?)
        .execute(db)
        .await
        .map_err(|_| failed())?;
    fs::rename(&partial, &target).map_err(|_| failed())?;
    prune(dir).map_err(|_| failed())
}

fn prune(dir: &DataDir) -> std::io::Result<()> {
    let mut backups: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir.backups())? {
        let entry = entry?;
        let name = entry.file_name();
        let is_backup = name
            .to_str()
            .and_then(|n| n.strip_prefix("devflow-")?.strip_suffix(".db"))
            .is_some_and(|v| v.parse::<i64>().is_ok());
        if is_backup {
            backups.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    backups.sort_by(|a, b| b.cmp(a));
    for (_, old) in backups.into_iter().skip(BACKUPS_KEPT) {
        fs::remove_file(old)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Row;

    async fn open() -> (tempfile::TempDir, DataDir, Store) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = DataDir::at(tmp.path().to_owned()).unwrap();
        let store = Store::open(&dir).await.unwrap();
        (tmp, dir, store)
    }

    #[tokio::test]
    async fn each_connection_enforces_foreign_keys() {
        let (_tmp, _dir, store) = open().await;
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(store.pool.acquire().await.unwrap());
        }
        assert!(store.pool.try_acquire().is_none(), "the pool is 4");
        for connection in &mut held {
            for (pragma, expected) in [
                ("PRAGMA foreign_keys", "1"),
                ("PRAGMA journal_mode", "wal"),
                ("PRAGMA synchronous", "1"),
                ("PRAGMA busy_timeout", "5000"),
            ] {
                let row = sqlx::query(pragma)
                    .fetch_one(&mut **connection)
                    .await
                    .unwrap();
                let value = row
                    .try_get::<i64, _>(0)
                    .map(|n| n.to_string())
                    .or_else(|_| row.try_get::<String, _>(0))
                    .unwrap();
                assert_eq!(value, expected, "{pragma}");
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn two_stores_can_write_to_one_file() {
        let (_tmp, dir, first) = open().await;
        let second = Store::open(&dir).await.unwrap();

        let writers = [first.clone(), second].map(|store| {
            tokio::spawn(async move {
                for _ in 0..200 {
                    sqlx::query("INSERT INTO settings (key, value) VALUES (?, '1')")
                        .bind(new_id())
                        .execute(&store.pool)
                        .await
                        .unwrap();
                }
            })
        });
        for writer in writers {
            writer.await.unwrap();
        }

        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM settings")
            .fetch_one(&first.pool)
            .await
            .unwrap();
        assert_eq!(count, 400);
    }
}
