//! Reading and changing single files.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::path::{Resolved, resolve};
use super::{ToolError, ToolOutput, Workspace};

/// The largest file that is read or written.
const MOST_BYTES: usize = 1 << 20;
const MOST_LINES: u32 = 2000;
const BOM: char = '\u{feff}';

pub fn read_file(
    ws: &mut Workspace,
    path: &str,
    start_line: Option<u32>,
    line_count: Option<u32>,
) -> Result<ToolOutput, ToolError> {
    let at = resolve(&ws.root, path)?;
    let content = load(&at.real)?;
    let start = start_line.unwrap_or(1).max(1);
    let count = line_count.unwrap_or(MOST_LINES).min(MOST_LINES);
    let lines = content.strip_prefix(BOM).unwrap_or(&content).lines();
    let total = lines.clone().count();
    let mut out = String::new();
    let shown = lines
        .enumerate()
        .skip(start as usize - 1)
        .take(count as usize);
    let mut next = start as usize;
    for (n, line) in shown {
        next = n + 2;
        out.push_str(&format!("{}\t{line}\n", n + 1));
    }
    // A file counts as read when some of it was shown.
    if !out.is_empty() || total == 0 {
        ws.seen.insert(key(&at), hash(content.as_bytes()));
    }
    if next <= total {
        let left = total - next + 1;
        out.push_str(&format!(
            "[{left} more lines; read on with start_line={next}]\n"
        ));
    }
    Ok(ToolOutput::ok(out))
}

pub fn edit_file(
    ws: &mut Workspace,
    path: &str,
    old_text: &str,
    new_text: &str,
) -> Result<ToolOutput, ToolError> {
    if old_text.is_empty() {
        return Err(ToolError::Invalid("old_text is empty.".into()));
    }
    let at = resolve(&ws.root, path)?;
    let content = unchanged(ws, &at)?;
    // The model writes `\n`, whatever the file uses, and a file can use both.
    let plain = old_text.replace("\r\n", "\n");
    let windows = crlf(&plain);
    let mut forms = vec![plain];
    if forms[0] != windows {
        forms.push(windows);
    }
    let count: usize = forms.iter().map(|f| content.matches(f).count()).sum();
    let found = forms.iter().find(|f| content.contains(*f));
    // `matches` skips a second match that overlaps the first.
    let old = match found {
        Some(old) if count == 1 && content.find(old) == content.rfind(old) => old,
        _ => {
            let count = if count == 1 { 2 } else { count };
            return Err(ToolError::Failed(format!(
                "old_text occurs {count} times, not once. Nothing was changed."
            )));
        }
    };
    let new = if old.contains("\r\n") || all_crlf(&content) {
        crlf(new_text)
    } else {
        new_text.into()
    };
    save(ws, &at, &content.replacen(old, &new, 1))?;
    Ok(ToolOutput::ok(format!("Changed {}.", key(&at))))
}

pub fn write_file(ws: &mut Workspace, path: &str, content: &str) -> Result<ToolOutput, ToolError> {
    let at = resolve(&ws.root, path)?;
    let content = if at.real.exists() {
        let old = unchanged(ws, &at)?;
        let mut new = content.strip_prefix(BOM).unwrap_or(content).to_owned();
        if all_crlf(&old) {
            new = crlf(&new);
        }
        if old.starts_with(BOM) {
            new.insert(0, BOM);
        }
        new
    } else {
        content.to_owned()
    };
    save(ws, &at, &content)?;
    Ok(ToolOutput::ok(format!("Wrote {}.", key(&at))))
}

pub fn delete_file(ws: &mut Workspace, path: &str) -> Result<ToolOutput, ToolError> {
    let at = resolve(&ws.root, path)?;
    if !at.real.is_file() {
        return Err(ToolError::Failed("There is no such file.".into()));
    }
    // A link goes, not what it leads to.
    fs::remove_file(&at.named).map_err(|e| failed("deleted", e))?;
    if at.named == at.real {
        ws.seen.remove(&key(&at));
    }
    // By its own name: what a link led to is still there.
    let named = at.named.strip_prefix(&at.root).unwrap_or(&at.named);
    let named = named.to_string_lossy().replace('\\', "/");
    Ok(ToolOutput::ok(format!("Deleted {named}.")))
}

/// The path in the tree, the same for every way of naming the file.
fn key(at: &Resolved) -> String {
    let inside = at.real.strip_prefix(&at.root).unwrap_or(&at.real);
    inside.to_string_lossy().replace('\\', "/")
}

fn hash(content: &[u8]) -> [u8; 32] {
    Sha256::digest(content).into()
}

fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// Whether every line ends the Windows way.
fn all_crlf(text: &str) -> bool {
    let crlf = text.matches("\r\n").count();
    crlf > 0 && crlf == text.matches('\n').count()
}

fn failed(what: &str, error: std::io::Error) -> ToolError {
    ToolError::Failed(format!("The file could not be {what}: {}.", error.kind()))
}

fn load(path: &Path) -> Result<String, ToolError> {
    // A pipe or a device would never end.
    if !path.is_file() {
        return Err(ToolError::Failed("There is no such file.".into()));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MOST_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| failed("read", e))?;
    if bytes.len() > MOST_BYTES {
        return Err(ToolError::Failed("The file is larger than 1 MiB.".into()));
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or_else(|| ToolError::Failed("The file is not text.".into()))
}

/// The content of a file the agent has read and nobody has changed since.
fn unchanged(ws: &Workspace, at: &Resolved) -> Result<String, ToolError> {
    let content = load(&at.real)?;
    match ws.seen.get(&key(at)) {
        Some(seen) if *seen == hash(content.as_bytes()) => Ok(content),
        Some(_) => Err(ToolError::Failed(
            "The file changed since you read it. Read it again.".into(),
        )),
        None => Err(ToolError::Failed(
            "Read the file before changing it.".into(),
        )),
    }
}

/// Replaces the file in one step, so that a failure leaves the old one.
fn save(ws: &mut Workspace, at: &Resolved, content: &str) -> Result<(), ToolError> {
    if content.len() > MOST_BYTES {
        return Err(ToolError::Failed("A file may be 1 MiB at most.".into()));
    }
    let folder = at.real.parent().unwrap_or(&at.root);
    fs::create_dir_all(folder).map_err(|e| failed("written", e))?;
    let beside = folder.join(format!(".devflow-{}", Uuid::now_v7()));
    let write = || {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&beside)?;
        file.write_all(content.as_bytes())?;
        if let Ok(old) = fs::metadata(&at.real) {
            // A read-only file stays as it is, on every system.
            if old.permissions().readonly() {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            file.set_permissions(old.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&beside, &at.real)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&beside);
        failed("written", e)
    })?;
    ws.seen.insert(key(at), hash(content.as_bytes()));
    Ok(())
}
