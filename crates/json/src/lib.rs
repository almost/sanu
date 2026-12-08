//! The JSON that `sanu --json` and `sanu serve` write, made from two texts and what
//! is known about them. It reads no files and asks nothing of git or the terminal,
//! so a browser build can give the same answer as the command.

mod compare;
mod encode;

pub use compare::{
    Answer, Content, Formats, Same, Texts, as_written, why_as_written, why_plain_tokens,
};
pub use encode::{WIDTH, file, languages, write, write_file};
pub use sanu::language::Language;

use sanu::diff::Present;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What we compare, and what git says about it.
#[derive(Clone, Debug)]
pub struct Change {
    /// The names to show, which need not be files anywhere.
    pub old_path: PathBuf,
    pub new_path: PathBuf,
    /// A side that is not there, like /dev/null for the command, is not the same as
    /// an empty file.
    pub old_present: bool,
    pub new_present: bool,
    pub old_mode: Option<Mode>,
    pub new_mode: Option<Mode>,
    /// The paths are the file's names in the repository, as git and `sanu serve` give
    /// them, so two different ones mean a rename.
    pub named: bool,
}

/// As git writes it, such as 100644.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode(pub String);

impl Mode {
    fn is_file(&self) -> bool {
        self.0.starts_with("100")
    }

    pub fn name(&self) -> Option<&'static str> {
        match self.0.as_str() {
            "100755" => Some("executable"),
            "120000" => Some("symbolic link"),
            "160000" => Some("submodule"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Changed,
    Added,
    Deleted,
    Renamed,
}

impl Change {
    /// Two texts that are both there, with no modes, as `sanu OLD NEW` compares them.
    pub fn between(old_path: impl Into<PathBuf>, new_path: impl Into<PathBuf>) -> Change {
        Change {
            old_path: old_path.into(),
            new_path: new_path.into(),
            old_present: true,
            new_present: true,
            old_mode: None,
            new_mode: None,
            named: false,
        }
    }

    pub fn status(&self) -> Status {
        match (self.old_present, self.new_present) {
            (false, true) => Status::Added,
            (true, false) => Status::Deleted,
            _ if self.named && self.old_path != self.new_path => Status::Renamed,
            _ => Status::Changed,
        }
    }

    /// The new path, or the old one of a file that is gone.
    pub fn path(&self) -> &Path {
        match self.status() {
            Status::Deleted => &self.old_path,
            _ => &self.new_path,
        }
    }

    /// Which files are there: a missing one is `/dev/null` for the command, and an
    /// empty file that is there differs from it.
    pub fn present(&self) -> Present {
        Present {
            old: Some(self.old_present),
            new: Some(self.new_present),
        }
    }

    pub fn mode_change(&self) -> Option<(&Mode, &Mode)> {
        let modes = (self.old_mode.as_ref()?, self.new_mode.as_ref()?);
        (modes.0 != modes.1).then_some(modes)
    }

    /// The language of the two texts: the path's, and for a `.h` file, by what the texts hold.
    pub fn language_of(&self, old: &str, new: &str) -> Option<Language> {
        Language::of_pair(self.language(), self.path(), old, new, self.present())
    }

    pub fn language(&self) -> Option<Language> {
        // git gives where a link points, and the commit of a submodule, as the text.
        let mut modes = [&self.old_mode, &self.new_mode].into_iter().flatten();
        if modes.any(|mode| !mode.is_file()) {
            return None;
        }
        match self.path().extension() {
            Some(_) => Language::from_path(self.path()).or_else(|| {
                let old = Language::from_path(&self.old_path);
                (self.status() == Status::Renamed && old == Some(Language::Toml))
                    .then_some(Language::Toml)
            }),
            None => Language::from_path(&self.old_path),
        }
    }
}

/// What `sanu --json --width WIDTH OLD NEW` writes for two texts, as one JSON value.
/// None is a side that is not there, as /dev/null is for the command; give it the
/// path /dev/null too to match the command exactly. `language` overrides the one the
/// paths give.
pub fn diff_texts(
    old: Option<&str>,
    new: Option<&str>,
    old_path: &str,
    new_path: &str,
    language: Option<Language>,
    width: u16,
) -> Value {
    let change = Change {
        old_present: old.is_some(),
        new_present: new.is_some(),
        ..Change::between(old_path, new_path)
    };
    let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());
    let language = language.or_else(|| change.language_of(old, new));
    let answer = Answer::of_texts(old, new, language, change.present(), Formats::Yes, |_| {
        width
    });
    file(&change, &answer, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_side_is_not_an_empty_one() {
        let added = diff_texts(None, Some("x = 1\n"), "/dev/null", "a.py", None, 40);
        assert_eq!(added["status"], "added");
        assert_eq!(added["old_path"], Value::Null);
        assert_eq!(added["language"], "python");
        let empty = diff_texts(Some(""), Some("x = 1\n"), "a.py", "a.py", None, 40);
        assert_eq!(empty["status"], "changed");
        assert_eq!(empty["width"], 40);
    }
}
