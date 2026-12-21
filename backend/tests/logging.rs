//! A failing command must not write the database password to its output.
use std::process::Command;

use sqlx::{ConnectOptions, PgPool};

const SECRET: &str = "s3cret-Passw0rd";

#[test]
fn a_failed_command_does_not_print_the_database_password() {
    for url in [
        format!("mysql://devflow:{SECRET}@127.0.0.1/devflow"), // refused by the settings
        format!("postgres://devflow:{SECRET}@127.0.0.1:notaport/devflow"),
        format!("postgres://devflow:{SECRET}@127.0.0.1:1/devflow"), // nothing listens there
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_devflow-api"))
            .arg("migrate")
            .env("DEVFLOW_DATABASE_URL", &url)
            .env("DEVFLOW_LOG_LEVEL", "DEBUG")
            .output()
            .unwrap();
        let output = [run.stdout, run.stderr].concat();
        let output = String::from_utf8_lossy(&output);
        assert!(!run.status.success(), "{output}");
        assert!(!output.is_empty(), "nothing was reported");
        assert!(!output.contains(SECRET), "{output}");
    }
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn migrate_does_not_log_the_role_passwords(pool: PgPool) {
    let run = Command::new(env!("CARGO_BIN_EXE_devflow-api"))
        .arg("migrate")
        .env(
            "DEVFLOW_DATABASE_URL",
            pool.connect_options().to_url_lossy().as_str(),
        )
        .env("DEVFLOW_LOG_LEVEL", "DEBUG")
        .env("DEVFLOW_API_DB_PASSWORD", SECRET)
        .env("DEVFLOW_WORKER_DB_PASSWORD", SECRET)
        .output()
        .unwrap();
    let output = [run.stdout, run.stderr].concat();
    let output = String::from_utf8_lossy(&output);
    assert!(run.status.success(), "{output}");
    assert!(!output.contains(SECRET), "{output}");
}
