//! Code nested some 100,000 deep overflows even our large stack, and that ends the
//! process at once. A file that could do it is long, so only a long file goes through
//! a second process, which we can lose.

use crate::files::{Change, Content};
use std::io;
use std::process::{Command, Stdio};

/// A level takes at least a byte, and so far none has taken 5 KB of the stack.
pub const SAFE_BYTES: usize = 50_000;

const IN_CHILD: &str = "SANU_IN_CHILD";

pub fn is_possible(change: &Change, content: &Content) -> bool {
    let Content::Texts { old, new } = content else {
        return false;
    };
    // The child reads the files again, and a pipe gives its text only once.
    let files = [&change.old_file, &change.new_file];
    let can_read_again = files
        .iter()
        .all(|file| file.is_file() || crate::files::is_missing(file));
    old.len().max(new.len()) > SAFE_BYTES
        && change.language().is_some()
        && can_read_again
        && std::env::var_os(IN_CHILD).is_none()
}

/// Does what we were asked to do, output and all. Gives the exit code, or None when
/// the process died. It writes nothing before the dangerous part is done.
pub fn run_in_child() -> io::Result<Option<i32>> {
    let status = Command::new(std::env::current_exe()?)
        .args(std::env::args_os().skip(1))
        .env(IN_CHILD, "1")
        .stderr(Stdio::null())
        .status()?;
    Ok(status.code())
}
