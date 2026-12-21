//! The limited database roles (issue #7). Needs PostgreSQL; `DATABASE_URL` must be a superuser.
use devflow_api::db;
use sqlx::{Connection, PgConnection, PgPool};

/// The SQLSTATE `sql` fails with as `role`, or "ran" when it does not fail.
async fn as_role(pool: &PgPool, role: &str, sql: &'static str) -> String {
    let mut tx = pool.begin().await.unwrap();
    let set = match role {
        "devflow_api" => "SET LOCAL ROLE devflow_api",
        _ => "SET LOCAL ROLE devflow_worker",
    };
    sqlx::query(set).execute(&mut *tx).await.unwrap();
    match sqlx::query(sql).execute(&mut *tx).await {
        Ok(_) => "ran".into(),
        Err(error) => error
            .as_database_error()
            .and_then(|error| error.code())
            .map(String::from)
            .unwrap_or_else(|| error.to_string()),
    }
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn neither_role_can_change_the_schema_or_rewrite_the_audit(pool: PgPool) {
    const DENIED: &str = "42501"; // insufficient_privilege
    for role in ["devflow_api", "devflow_worker"] {
        for sql in [
            "CREATE TABLE intruder (id int)",
            "DROP TABLE tasks",
            "ALTER TABLE audit_events DISABLE TRIGGER ALL",
            "UPDATE audit_events SET outcome = 'failure'",
            "DELETE FROM audit_events",
            "TRUNCATE audit_events",
            "TRUNCATE tasks CASCADE",
        ] {
            assert_eq!(as_role(&pool, role, sql).await, DENIED, "{role}: {sql}");
        }
    }
    for sql in [
        "SELECT * FROM users",
        "SELECT * FROM sessions",
        "SELECT * FROM personal_access_tokens",
        "DELETE FROM tasks",
    ] {
        assert_eq!(as_role(&pool, "devflow_worker", sql).await, DENIED, "{sql}");
    }
    for sql in [
        "SELECT * FROM checkpoints",
        "DELETE FROM tasks",
        "DELETE FROM users",
    ] {
        assert_eq!(as_role(&pool, "devflow_api", sql).await, DENIED, "{sql}");
    }
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn migrate_enables_the_logins_with_the_given_passwords(pool: PgPool) {
    // Any character: the password is quoted by the database, not pasted into the statement.
    let password = "p'w\"d\\ $1 %s;";
    db::enable_logins(&pool, Some(password), None)
        .await
        .unwrap();
    let options = (*pool.connect_options()).clone().username("devflow_api");
    let mut conn = PgConnection::connect_with(&options.clone().password(password))
        .await
        .unwrap();
    let who: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(who, "devflow_api");
}
