//! Gives the program the commit it was built from, as SANU_COMMIT.

use std::path::Path;
use std::process::Command;

fn git(dir: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(arguments)
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    (output.status.success()).then(|| text.trim().to_string())
}

fn watch(dir: &Path, arguments: &[&str]) {
    if let Some(path) = git(dir, arguments).filter(|path| !path.is_empty()) {
        // git prints a path relative to dir, which is where we ran it.
        println!("cargo:rerun-if-changed={}", dir.join(path).display());
    }
}

fn commit(sanu: &Path) -> Option<String> {
    let hash =
        git(sanu, &["log", "-1", "--format=%h", "--", "."]).filter(|hash| !hash.is_empty())?;
    let changes = git(sanu, &["status", "--porcelain", "--", "."])?;
    Some(match changes.is_empty() {
        true => hash,
        false => format!("{hash}-dirty"),
    })
}

fn main() {
    let sanu = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=../sanu/src");
    watch(&sanu, &["rev-parse", "--git-path", "HEAD"]);
    if let Some(reference) = git(&sanu, &["symbolic-ref", "-q", "HEAD"]) {
        watch(&sanu, &["rev-parse", "--git-path", &reference]);
    }
    watch(&sanu, &["rev-parse", "--git-path", "index"]);
    let commit = commit(&sanu).unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=SANU_COMMIT={commit}");
}
