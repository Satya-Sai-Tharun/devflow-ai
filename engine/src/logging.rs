//! Log files. They hold codes, IDs, counts and durations, never content or keys (ADR 0022).

use tracing::Level;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::error::Error;
use crate::paths::DataDir;

const FILES_KEPT: usize = 7;

/// Writes what is still buffered when it is dropped. Keep it for the life of the process.
pub struct LogGuard(#[allow(dead_code)] WorkerGuard);

/// Sends DevFlow's own records, `info` and above, to a file a day in `logs/`.
/// Call it once. Libraries are left out: they may log addresses or content.
pub fn init_logging(dir: &DataDir) -> Result<LogGuard, Error> {
    let failed = || Error::internal("The log file could not be opened.");
    let files = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("devflow")
        .filename_suffix("log")
        .max_log_files(FILES_KEPT)
        .build(dir.logs())
        .map_err(|_| failed())?;
    let (writer, guard) = tracing_appender::non_blocking(files);
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer),
        )
        // A target is matched by its start, so this covers `devflow_engine` and the programs.
        .with(Targets::new().with_target("devflow", Level::INFO))
        .try_init()
        .map_err(|_| failed())?;
    Ok(LogGuard(guard))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    // The only test that may install the global subscriber.
    #[test]
    fn a_file_a_day_is_written_and_seven_are_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = DataDir::at(tmp.path().to_owned()).unwrap();
        for day in 1..=8 {
            let old = dir.logs().join(format!("devflow.2000-01-0{day}.log"));
            std::fs::write(old, "old").unwrap();
        }

        let guard = init_logging(&dir).unwrap();
        tracing::info!(code = "marker-ours", "ours");
        tracing::debug!("marker-debug");
        tracing::error!(target: "some_library", "marker-library");
        drop(guard);

        // A daily file is named `devflow.YYYY-MM-DD.log`.
        let ours = std::fs::read_dir(dir.logs())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                std::fs::read_to_string(path)
                    .unwrap()
                    .contains("marker-ours")
            })
            .unwrap();
        let name = ours.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), "devflow.2000-01-01.log".len(), "{name}");

        let texts: Vec<String> = std::fs::read_dir(dir.logs())
            .unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect();
        assert_eq!(texts.len(), 7);
        let all = texts.concat();
        assert!(all.contains("marker-ours"), "{all}");
        assert!(!all.contains("marker-debug"), "{all}");
        assert!(!all.contains("marker-library"), "{all}");

        assert_eq!(init_logging(&dir).err().unwrap().code, ErrorCode::Internal);
    }
}
