//! Running one command: with a time limit, bounded output, without the user's
//! keys, and with nothing left running afterwards (docs/SECURITY.md, S7, S9, S10).

use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use process_wrap::tokio::{ChildWrapper, CommandWrap};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use crate::error::{Error, ErrorCode};

/// Bytes kept of the start and of the end of the output.
const KEEP: usize = 100_000;
/// Time to end when asked, and to hand over the last output.
const GRACE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    /// `None` when the command was ended.
    pub exit_code: Option<i32>,
    /// Standard output and error in the order written, without colour codes. Of
    /// a long one, the start and the end.
    pub output: String,
    pub duration_ms: i64,
    pub end: End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Exited,
    TimedOut,
    Cancelled,
}

/// The processes of a command. They end when this is dropped.
struct Tree(Box<dyn ChildWrapper>);

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = self.0.start_kill();
    }
}

pub async fn run(
    command: &str,
    folder: &Path,
    limit: Duration,
    cancel: &CancellationToken,
    on_output: &mut (dyn FnMut(&str) + Send),
) -> Result<CommandResult, Error> {
    if cfg!(windows) && command.contains(['\n', '\r']) {
        return Err(Error {
            code: ErrorCode::InvalidInput,
            message: "A command has to be one line.".into(),
            detail: None,
        });
    }
    let mut shell = shell(command);
    shell.current_dir(folder);
    watch(shell, limit, cancel, on_output).await
}

/// Runs a prepared program the same way: bounded in time and output, and with
/// its tree ended afterwards.
pub(super) async fn watch(
    mut program: Command,
    limit: Duration,
    cancel: &CancellationToken,
    on_output: &mut (dyn FnMut(&str) + Send),
) -> Result<CommandResult, Error> {
    let failed = |e: std::io::Error| Error {
        detail: Some(e.to_string()),
        ..Error::internal("The command could not be started.")
    };
    let started = Instant::now();
    // One pipe for both, so that the order is the one they were written in.
    let (mut reader, writer) = std::io::pipe().map_err(failed)?;
    let mut tree = {
        program
            .stdin(Stdio::null())
            .stdout(writer.try_clone().map_err(failed)?)
            .stderr(writer);
        // Dropped at the end of this block, with its ends of the pipe.
        Tree(wrap(program).spawn().map_err(failed)?)
    };

    let (sender, mut chunks) = mpsc::channel::<Vec<u8>>(16);
    // A thread of its own: a process that got away could keep the pipe open.
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        while let Ok(n @ 1..) = reader.read(&mut buffer) {
            if sender.blocking_send(buffer[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let mut sink = Sink::new(on_output);
    let mut open = true;
    let mut status = None;
    let deadline = sleep(limit);
    tokio::pin!(deadline);
    let end = loop {
        tokio::select! {
            chunk = chunks.recv(), if open => match chunk {
                Some(chunk) => sink.take(&chunk),
                None => open = false,
            },
            // The shell only, not what it left running.
            exited = tree.0.inner_mut().wait() => {
                status = exited.ok();
                break End::Exited;
            }
            () = &mut deadline => break End::TimedOut,
            () = cancel.cancelled() => break End::Cancelled,
        }
    };

    if end != End::Exited {
        // Windows has no polite way to ask.
        #[cfg(unix)]
        {
            let _ = tree.0.signal(15);
            // The whole second, also when the output is closed already.
            let _ = tokio::join!(sleep(GRACE), timeout(GRACE, sink.drain(&mut chunks)));
        }
    } else {
        let _ = timeout(GRACE / 2, sink.drain(&mut chunks)).await;
    }
    // Whatever is still running, in the foreground or not.
    let _ = tree.0.start_kill();
    let _ = timeout(GRACE, sink.drain(&mut chunks)).await;
    let _ = timeout(GRACE, tree.0.wait()).await;

    Ok(CommandResult {
        exit_code: status.and_then(|s| s.code()),
        output: sink.finish(),
        duration_ms: started.elapsed().as_millis().try_into().unwrap_or(i64::MAX),
        end,
    })
}

fn shell(command: &str) -> Command {
    #[cfg(windows)]
    let mut shell = {
        let mut shell = Command::new("cmd");
        // `cmd` does not read quotes the way `arg` would write them.
        shell.raw_arg(format!("/D /S /C \"{command}\""));
        shell
    };
    #[cfg(not(windows))]
    let mut shell = {
        let mut shell = Command::new("sh");
        shell.arg("-c").arg(command);
        shell
    };
    without_keys(&mut shell);
    shell
}

pub(super) fn without_keys(program: &mut Command) {
    for (name, _) in std::env::vars_os() {
        if is_private(&name.to_string_lossy()) {
            program.env_remove(name);
        }
    }
}

fn is_private(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("DEVFLOW_")
        || ["_API_KEY", "_TOKEN", "_SECRET"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// In a process group, or a job object, so that its children end with it.
fn wrap(command: Command) -> CommandWrap {
    let mut wrap = CommandWrap::from(command);
    #[cfg(unix)]
    wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
    #[cfg(windows)]
    {
        // Or each command opens a window when the parent has no console. Before
        // the job object, which would overwrite a flag set on the command.
        const NO_WINDOW: u32 = 0x0800_0000;
        wrap.wrap(process_wrap::tokio::CreationFlags(NO_WINDOW));
        wrap.wrap(process_wrap::tokio::JobObject);
    }
    wrap.wrap(process_wrap::tokio::KillOnDrop);
    wrap
}

/// Turns the bytes of the pipe into the output.
struct Sink<'a> {
    on_output: &'a mut (dyn FnMut(&str) + Send),
    /// The start of a character that the last read cut.
    pending: Vec<u8>,
    code: Code,
    head: String,
    tail: String,
    left_out: usize,
}

/// Where the reading of a terminal code is.
#[derive(Clone, Copy)]
enum Code {
    Text,
    Escape,
    /// `ESC [`, ended by a letter or a sign.
    Control,
    /// `ESC ]`, ended by BEL or `ESC \`.
    System,
}

impl<'a> Sink<'a> {
    fn new(on_output: &'a mut (dyn FnMut(&str) + Send)) -> Self {
        Self {
            on_output,
            pending: Vec::new(),
            code: Code::Text,
            head: String::new(),
            tail: String::new(),
            left_out: 0,
        }
    }

    async fn drain(&mut self, chunks: &mut mpsc::Receiver<Vec<u8>>) {
        while let Some(chunk) = chunks.recv().await {
            self.take(&chunk);
        }
    }

    fn take(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
        let mut text = String::new();
        let mut rest = self.pending.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    text.push_str(valid);
                    rest = &[];
                    break;
                }
                Err(e) => {
                    let (valid, after) = rest.split_at(e.valid_up_to());
                    text.push_str(&String::from_utf8_lossy(valid));
                    match e.error_len() {
                        Some(n) => {
                            text.push('\u{fffd}');
                            rest = &after[n..];
                        }
                        None => {
                            rest = after;
                            break;
                        }
                    }
                }
            }
        }
        self.pending = rest.to_vec();
        self.add(&text);
    }

    fn add(&mut self, text: &str) {
        let plain: String = text.chars().filter(|c| self.is_text(*c)).collect();
        if plain.is_empty() {
            return;
        }
        (self.on_output)(&plain);
        let mut more = plain.as_str();
        if self.tail.is_empty() && self.left_out == 0 {
            let room = more.floor_char_boundary(KEEP - self.head.len());
            self.head.push_str(&more[..room]);
            more = &more[room..];
        }
        self.tail.push_str(more);
        if self.tail.len() > 2 * KEEP {
            let cut = self.tail.ceil_char_boundary(self.tail.len() - KEEP);
            self.tail.drain(..cut);
            self.left_out += cut;
        }
    }

    fn is_text(&mut self, c: char) -> bool {
        let (next, text) = match (self.code, c) {
            (Code::Text, '\x1b') => (Code::Escape, false),
            (Code::Text, _) => (Code::Text, true),
            (Code::Escape, '[') => (Code::Control, false),
            (Code::Escape, ']') => (Code::System, false),
            // A sign before the last letter, as in `ESC ( B`.
            (Code::Escape, ' '..='/') => (Code::Escape, false),
            // No code goes past its line: one that never ends would hide the rest.
            (Code::Control | Code::System, '\n') => (Code::Text, true),
            (Code::Escape, _) => (Code::Text, false),
            (Code::Control, '@'..='~') => (Code::Text, false),
            (Code::Control, _) => (Code::Control, false),
            (Code::System, '\x07') => (Code::Text, false),
            (Code::System, '\x1b') => (Code::Escape, false),
            (Code::System, _) => (Code::System, false),
        };
        self.code = next;
        text
    }

    fn finish(mut self) -> String {
        if !self.pending.is_empty() {
            self.add("\u{fffd}");
        }
        if self.tail.len() > KEEP {
            let cut = self.tail.ceil_char_boundary(self.tail.len() - KEEP);
            self.tail.drain(..cut);
            self.left_out += cut;
        }
        if self.left_out > 0 {
            let note = format!("\n[… {} bytes left out …]\n", self.left_out);
            self.head.push_str(&note);
        }
        self.head + &self.tail
    }
}

/// The first and last parts of `output`, `max_chars` of them together.
pub fn shorten(output: &str, max_chars: usize) -> String {
    let total = output.chars().count();
    if total <= max_chars {
        return output.into();
    }
    let head = max_chars / 2;
    let at = |n| {
        output
            .char_indices()
            .nth(n)
            .map_or(output.len(), |(i, _)| i)
    };
    format!(
        "{}\n[… {} characters left out …]\n{}",
        &output[..at(head)],
        total - max_chars,
        &output[at(total - (max_chars - head))..]
    )
}
