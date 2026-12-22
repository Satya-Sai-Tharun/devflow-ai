//! Rebuilds `sqlx::migrate!` when a migration is added.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
