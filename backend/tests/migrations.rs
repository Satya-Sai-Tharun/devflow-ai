//! Needs an empty, local, disposable PostgreSQL database whose name ends in `_test`:
//! `cargo test --test migrations -- --ignored`
use devflow_api::config::{Environment, Settings};
use devflow_api::db;

#[tokio::test]
#[ignore = "needs PostgreSQL"]
async fn fresh_database_migrates_and_becomes_ready() {
    let settings = Settings::load().unwrap();
    let options: sqlx::postgres::PgConnectOptions = settings.database_url.parse().unwrap();
    assert!(
        settings.environment != Environment::Production
            && ["localhost", "127.0.0.1", "::1"].contains(&options.get_host())
            && options
                .get_database()
                .is_some_and(|name| name.ends_with("_test")),
        "integration tests require a local, non-production database named *_test"
    );
    let pool = db::pool(&settings.database_url).unwrap();
    let relations: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables \
         WHERE table_schema NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        relations, 0,
        "integration database must be empty before the test"
    );

    assert!(!db::is_ready(&pool).await);
    db::MIGRATOR.run(&pool).await.unwrap();
    assert!(db::is_ready(&pool).await);
    db::MIGRATOR.run(&pool).await.unwrap();
    assert!(db::is_ready(&pool).await);
}
