pub use sanu_json::Content;
use std::ffi::OsStr;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// What we compare, and where its texts are.
#[derive(Clone, Debug)]
pub struct Change {
    pub about: sanu_json::Change,
    /// Where the text is, which for git can be a temporary file with any name.
    pub old_file: PathBuf,
    pub new_file: PathBuf,
}

/// git writes a dot for a side that is not there.
pub fn read_mode(mode: &OsStr) -> Option<sanu_json::Mode> {
    let mode = mode.to_str()?;
    let is_mode = !mode.is_empty() && mode.bytes().all(|b| b.is_ascii_digit());
    is_mode.then(|| sanu_json::Mode(mode.to_string()))
}

impl Change {
    /// Each side is there unless its file is /dev/null.
    pub fn new(about: sanu_json::Change, old_file: PathBuf, new_file: PathBuf) -> Change {
        let about = sanu_json::Change {
            old_present: !is_missing(&old_file),
            new_present: !is_missing(&new_file),
            ..about
        };
        Change {
            about,
            old_file,
            new_file,
        }
    }

    pub fn between(old: &Path, new: &Path) -> Change {
        Change::new(sanu_json::Change::between(old, new), old.into(), new.into())
    }

    pub fn at(path: &Path) -> Change {
        Change::between(path, path)
    }
}

impl Deref for Change {
    type Target = sanu_json::Change;

    fn deref(&self) -> &sanu_json::Change {
        &self.about
    }
}

pub fn is_missing(file: &Path) -> bool {
    file == Path::new("/dev/null")
}

pub fn read(old: &Path, new: &Path) -> Result<Content, String> {
    let (old_bytes, new_bytes) = (read_one(old)?, read_one(new)?);
    if is_binary(&old_bytes) || is_binary(&new_bytes) {
        let (before, after) = (old_bytes.len(), new_bytes.len());
        return Ok(Content::NotShown(
            match (is_missing(old), is_missing(new)) {
                _ if old_bytes == new_bytes => "Binary, and the same on both sides".to_string(),
                (true, _) => format!("Binary, {after} bytes"),
                (_, true) => format!("Binary, {before} bytes"),
                _ => format!("Binary, and changed from {before} to {after} bytes"),
            },
        ));
    }
    let side = match (
        std::str::from_utf8(&old_bytes),
        std::str::from_utf8(&new_bytes),
    ) {
        (Ok(old), Ok(new)) => {
            return Ok(Content::Texts {
                old: old.to_string(),
                new: new.to_string(),
            });
        }
        (Err(_), Err(_)) => "both sides are",
        (Err(_), _) => "the old side is",
        (_, Err(_)) => "the new side is",
    };
    Ok(Content::NotShown(format!(
        "Not shown, as {side} not UTF-8 text"
    )))
}

fn read_one(file: &Path) -> Result<Vec<u8>, String> {
    if is_missing(file) {
        return Ok(vec![]);
    }
    std::fs::read(file).map_err(|error| format!("cannot read {}: {error}", file.display()))
}

/// The same rule as git's.
fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|byte| *byte == 0)
}
