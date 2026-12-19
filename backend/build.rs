//! `sqlx::migrate!` embeds the migrations, but Cargo does not watch them by itself: without this an
//! incremental build can ship a binary that lacks a newly added migration.
fn main() {
    println!("cargo::rerun-if-changed=migrations");
}
