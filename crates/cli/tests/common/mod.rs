use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub const SANU: &str = env!("CARGO_BIN_EXE_sanu");

/// An empty folder of its own for each test.
pub fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A program that sees nothing of the settings of whoever runs the tests.
pub fn program(name: &str, folder: &Path) -> Command {
    let mut command = Command::new(name);
    command.current_dir(folder).env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    command
}

pub fn text(output: &Output) -> String {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// The lines, so that a test can show them without their line endings.
// Not every test file uses it.
#[allow(dead_code)]
pub fn lines(output: &Output) -> Vec<String> {
    text(output).lines().map(String::from).collect()
}
