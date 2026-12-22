//! Questions on the terminal. They go to standard error, so that standard output
//! stays what `--json` promises.

use std::io::{BufRead, IsTerminal, Write};

/// Whether there is somebody to ask.
pub fn terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

pub fn line(question: &str) -> String {
    eprint!("{question} ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    answer.trim().to_owned()
}

/// Only a yes is a yes.
pub fn yes(question: &str) -> bool {
    let answer = line(&format!("{question} [y/N]"));
    answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
}

/// Read without showing it, or from a pipe. Never an argument, which other
/// programs and the shell's history would see.
pub fn key() -> std::io::Result<String> {
    if std::io::stdin().is_terminal() {
        return rpassword::prompt_password("Key: ");
    }
    let mut key = String::new();
    std::io::stdin().lock().read_line(&mut key)?;
    Ok(key.trim().to_owned())
}
