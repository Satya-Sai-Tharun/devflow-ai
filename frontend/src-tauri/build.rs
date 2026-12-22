fn main() {
    // The window's files have to be there to compile, also for the tests, which
    // show none. `npm run build` fills the folder.
    let _ = std::fs::create_dir_all("../out");
    tauri_build::build()
}
