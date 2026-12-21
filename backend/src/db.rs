//! PostgreSQL pool and readiness.
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::{ConnectOptions, PgPool};

/// Migrations are embedded in the binary at compile time.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

const READINESS_TIMEOUT: Duration = Duration::from_secs(2);

/// Lazy pool: liveness works while PostgreSQL is down.
pub fn pool(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy(url)
}

/// Lets the limited roles of migration 0017 sign in with these passwords; `None` leaves a role
/// as it is. The database does the quoting; the connection logs no statement, so the passwords
/// stay out of this program's logs.
pub async fn enable_logins(
    pool: &PgPool,
    api: Option<&str>,
    worker: Option<&str>,
) -> Result<(), sqlx::Error> {
    let mut conn = (*pool.connect_options())
        .clone()
        .disable_statement_logging()
        .connect()
        .await?;
    for (statement, password) in [
        ("ALTER ROLE devflow_api LOGIN PASSWORD %L", api),
        ("ALTER ROLE devflow_worker LOGIN PASSWORD %L", worker),
    ] {
        let Some(password) = password else { continue };
        let alter: String = sqlx::query_scalar("SELECT format($1, $2)")
            .bind(statement)
            .bind(password)
            .fetch_one(&mut conn)
            .await?;
        sqlx::query(sqlx::AssertSqlSafe(alter))
            .execute(&mut conn)
            .await?;
    }
    Ok(())
}

/// `applied` is (version, succeeded) ordered by version; `expected` is ordered too.
pub fn migrations_are_current(applied: &[(i64, bool)], expected: &[i64]) -> bool {
    !expected.is_empty()
        && applied.len() == expected.len()
        && applied
            .iter()
            .zip(expected)
            .all(|((version, success), wanted)| *success && version == wanted)
}

/// Fails closed: any error or timeout means not ready.
pub async fn is_ready(pool: &PgPool) -> bool {
    let query = sqlx::query_as::<_, (i64, bool)>(
        "SELECT version, success FROM _sqlx_migrations ORDER BY version",
    )
    .fetch_all(pool);
    let expected: Vec<i64> = MIGRATOR.iter().map(|migration| migration.version).collect();
    // Only the kind of failure is logged: error text can carry host or user details.
    let reason = match tokio::time::timeout(READINESS_TIMEOUT, query).await {
        Ok(Ok(applied)) => return migrations_are_current(&applied, &expected),
        Ok(Err(sqlx::Error::Database(_))) => "database error",
        Ok(Err(sqlx::Error::PoolTimedOut)) | Err(_) => "timeout",
        Ok(Err(sqlx::Error::Io(_))) => "connection error",
        Ok(Err(_)) => "query error",
    };
    tracing::warn!(reason, "database readiness probe failed");
    false
}
