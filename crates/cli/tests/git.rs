//! What someone sees who sets GIT_EXTERNAL_DIFF to `sanu` and runs `git diff`.

mod common;

use common::{SANU, folder, lines, program, text};
use serde_json::Value;
use std::path::{Path, PathBuf};

struct Repository(PathBuf);

impl Repository {
    fn new(test: &str) -> Repository {
        let repository = Repository(folder(test));
        repository.git(&["init", "--quiet", "--initial-branch=main"]);
        repository
    }

    fn git(&self, arguments: &[&str]) -> std::process::Output {
        self.git_with(SANU, arguments)
    }

    fn git_with(&self, external_diff: &str, arguments: &[&str]) -> std::process::Output {
        program("git", &self.0)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_EXTERNAL_DIFF", external_diff)
            .env("COLUMNS", "80")
            .args([
                "-c",
                "user.name=Someone",
                "-c",
                "user.email=someone@example.com",
            ])
            .args(arguments)
            .output()
            .unwrap()
    }

    fn write(&self, path: &str, contents: impl AsRef<[u8]>) {
        std::fs::write(self.0.join(path), contents).unwrap();
    }

    fn commit(&self) {
        self.git(&["add", "--all"]);
        text(&self.git(&["commit", "--quiet", "--message=A commit"]));
    }

    fn file(&self, path: &str) -> PathBuf {
        Path::new(&self.0).join(path)
    }
}

/// The header of each file is the first line after an empty one.
fn files(output: &std::process::Output) -> Vec<Vec<String>> {
    let mut files = vec![vec![]];
    for line in lines(output) {
        match line.is_empty() {
            true => files.push(vec![]),
            false => files.last_mut().unwrap().push(line),
        }
    }
    files
}

#[cfg(unix)]
#[test]
fn every_kind_of_change_shows() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let repository = Repository::new("kinds");
    repository.write("binary.png", b"\x89PNG\0\x01");
    repository.write("changed.py", "x = [1,\n  2]\n");
    repository.write("deleted.ts", "let gone = 1;\n");
    repository.write("latin.txt", "caf\u{e9}\n");
    repository.write("layout.py", "x = [1,\n  2]\n");
    repository.write("mode.py", "x = 1\n");
    let long = "let a = 1;\nlet b = 2;\nlet c = 3;\nlet d = 4;\nlet e = 5;\n";
    repository.write("old name.ts", long);
    symlink("changed.py", repository.file("points.py")).unwrap();
    repository.commit();

    repository.write("binary.png", b"\x89PNG\0\x01\x02");
    repository.write("changed.py", "x = [1, 3]\n");
    std::fs::remove_file(repository.file("deleted.ts")).unwrap();
    repository.write("latin.txt", b"caf\xe9\n");
    repository.write("layout.py", "x = [1, 2]\n");
    let executable = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(repository.file("mode.py"), executable).unwrap();
    std::fs::remove_file(repository.file("old name.ts")).unwrap();
    repository.write("renamed.ts", long.replace('5', "6"));
    std::fs::remove_file(repository.file("points.py")).unwrap();
    symlink("layout.py", repository.file("points.py")).unwrap();
    repository.write("-new.py", "def f():\n    return 1\n");
    repository.git(&["add", "--all"]);

    let output = repository.git(&["diff", "--cached", "--find-renames"]);
    let expected = [
        &["-new.py, new file", "  1 + def f():", "  2 +     return 1"][..],
        &["binary.png", "Binary, and changed from 6 to 7 bytes"],
        &[
            "changed.py",
            "  1     - x = [1, 2]",
            "                  ^",
            "      1 + x = [1, 3]",
            "                  ^",
        ],
        &["deleted.ts, deleted", "  1 - let gone = 1;"],
        &["latin.txt", "Not shown, as the new side is not UTF-8 text"],
        &["layout.py", "Formatting only"],
        &["mode.py, mode 100644 → 100755 (executable)"],
        &[
            "points.py",
            "Shown as written: we cannot format this language",
            "  1     - changed.py",
            "          ^^^^^^^",
            "      1 + layout.py",
            "          ^^^^^^",
        ],
        &["old name.ts → renamed.ts, renamed", "  1   1   let a = 1;"],
    ];
    let files = files(&output);
    for (file, expected) in files.iter().zip(&expected) {
        assert_eq!(file[..expected.len()], **expected);
    }
    assert_eq!(files.len(), expected.len(), "{files:#?}");
}

#[test]
fn a_file_with_a_conflict_does_not_stop_git() {
    let repository = Repository::new("conflict");
    repository.write("both.py", "x = 1\n");
    repository.write("last.py", "y = 1\n");
    repository.commit();
    repository.git(&["checkout", "--quiet", "-b", "other"]);
    repository.write("both.py", "x = 2\n");
    repository.commit();
    repository.git(&["checkout", "--quiet", "main"]);
    repository.write("both.py", "x = 3\n");
    repository.commit();
    assert!(!repository.git(&["merge", "other"]).status.success());
    repository.write("last.py", "y = 2\n");

    repository.git(&["add", "last.py"]);

    let files = files(&repository.git(&["diff", "--cached"]));
    assert_eq!(files[0], ["both.py", "Not merged yet"]);
    assert_eq!(files[1][0], "last.py");
}

#[test]
fn json_gives_a_line_for_each_file() {
    let repository = Repository::new("json_lines");
    repository.write("a.py", "x = 1\n");
    repository.write("b.ts", "let x = 1;\n");
    repository.commit();
    repository.write("a.py", "x = 2\n");
    std::fs::remove_file(repository.file("b.ts")).unwrap();

    let output = repository.git_with(&format!("'{SANU}' --json"), &["diff"]);
    let files = lines(&output);
    let files: Vec<Value> = files
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let about = |file: &Value| {
        ["path", "status", "language", "new_mode"].map(|name| file[name].as_str().map(String::from))
    };
    let expected = |values: [&str; 3]| values.map(|value| Some(value.to_string()));
    assert_eq!(
        about(&files[0])[..3],
        expected(["a.py", "changed", "python"])
    );
    assert_eq!(
        about(&files[1])[..3],
        expected(["b.ts", "deleted", "typescript"])
    );
    assert_eq!(about(&files[0])[3].as_deref(), Some("100644"));
    assert_eq!(about(&files[1])[3], None);
}

const HTML: &str = "<div>\n  <a class=\"button\" href=\"{{ url }}\" title=\"Save\">Go</a>\n  <p>One</p>\n  <p>Two</p>\n</div>\n";

#[test]
fn html_files_added_deleted_changed_and_renamed_show_through_git() {
    let repository = Repository::new("html_kinds");
    repository.write("changed.html", HTML);
    repository.write("deleted.htm", HTML.replace("One", "Gone"));
    repository.write("old.html", HTML);
    repository.commit();

    repository.write("changed.html", HTML.replace("Save", "Save it"));
    std::fs::remove_file(repository.file("deleted.htm")).unwrap();
    std::fs::remove_file(repository.file("old.html")).unwrap();
    repository.write("renamed.html", HTML.replace("One", "Uno"));
    repository.write("added.htm", "<p>A new page</p>\n<p>Nothing else here</p>\n");
    repository.git(&["add", "--all"]);

    let output = repository.git_with(
        &format!("'{SANU}' --json"),
        &["diff", "--cached", "--find-renames"],
    );
    let json: Vec<Value> = lines(&output)
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let about = |file: &Value| {
        let name = |key: &str| file[key].as_str().map(String::from);
        (name("path"), name("status"), name("language"))
    };
    let expected = [
        ("added.htm", "added"),
        ("changed.html", "changed"),
        ("deleted.htm", "deleted"),
        ("renamed.html", "renamed"),
    ];
    let found: Vec<_> = json.iter().map(about).collect();
    let expected: Vec<_> = expected
        .iter()
        .map(|(path, status)| {
            let owned = |text: &str| Some(text.to_string());
            (owned(path), owned(status), owned("html"))
        })
        .collect();
    assert_eq!(found, expected);
    assert_eq!(json[3]["old_path"], "old.html");
    assert!(json.iter().all(|file| file["as_written"].is_null()));

    // The plain view names each one too.
    let output = repository.git(&["diff", "--cached", "--find-renames"]);
    let shown = files(&output);
    let headers: Vec<&str> = shown.iter().map(|file| file[0].as_str()).collect();
    assert_eq!(
        headers,
        [
            "added.htm, new file",
            "changed.html",
            "deleted.htm, deleted",
            "old.html → renamed.html, renamed"
        ]
    );
}

#[test]
fn toml_changes_use_repository_paths() {
    let repository = Repository::new("toml-git");
    let content = "a = 1\nb = 2\nc = 3\nd = 4\ne = 5\n";
    repository.write("delete.toml", "a = 1\n");
    repository.write("old.toml", content);
    repository.write("source.txt", content.replace('1', "10"));
    repository.commit();
    std::fs::remove_file(repository.file("delete.toml")).unwrap();
    std::fs::rename(repository.file("old.toml"), repository.file("renamed.txt")).unwrap();
    std::fs::rename(
        repository.file("source.txt"),
        repository.file("target.toml"),
    )
    .unwrap();
    repository.write("added.toml", "a = 2\n");
    repository.git(&["add", "--all"]);
    let args = ["diff", "--cached", "--find-renames"];
    let output = repository.git_with(&format!("'{SANU}' --json"), &args);
    let files: Vec<Value> = lines(&output)
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for (path, status) in [
        ("added.toml", "added"),
        ("delete.toml", "deleted"),
        ("renamed.txt", "renamed"),
        ("target.toml", "renamed"),
    ] {
        let file = files
            .iter()
            .find(|file| file["path"] == path)
            .unwrap_or_else(|| panic!("{files:#?}"));
        assert_eq!(file["status"], status);
        assert_eq!(file["language"], "toml");
    }
    let output = text(&repository.git(&args));
    assert!(
        !output.contains("we cannot format this language"),
        "{output}"
    );
}

#[cfg(unix)]
#[test]
fn css_files_show_through_git() {
    let repository = Repository::new("css");
    repository.write("cards.css", ".card .title {\n  gap: 0.5rem;\n}\n");
    repository.write("layout.css", ".grid{display:grid}\n");
    repository.write("draft.css", ".a { color: red }\n");
    repository.commit();
    repository.write(
        "cards.css",
        ".card .heading {\n  gap: 0.75rem;\n  display: grid;\n}\n",
    );
    repository.write("layout.css", ".grid {\n  display: grid;\n}\n");
    repository.write("draft.css", ".a { color: blue;\n");
    repository.write("new.css", ".b {\n  color: red;\n}\n");

    repository.git(&["add", "--all"]);
    let output = repository.git(&["diff", "--cached"]);
    let expected = [
        &[
            "cards.css",
            "  1     - .card .title {",
            "                 ^^^^^",
            "  2     -   gap: 0.5rem;",
            "                 ^^^^^^",
            "      1 + .card .heading {",
            "                 ^^^^^^^",
            "      2 +   gap: 0.75rem;",
            "                 ^^^^^^^",
            "      3 +   display: grid;",
            "  3   4   }",
        ][..],
        &[
            "draft.css",
            "Shown as written: new side, syntax error at line 2",
            "  1     - .a { color: red }",
            "             ^        ^^^^^",
            "      1 + .a { color: blue;",
            "             ^        ^^^^^",
        ],
        &["layout.css", "Formatting only"],
        &[
            "new.css, new file",
            "  1 + .b {",
            "  2 +   color: red;",
            "  3 + }",
        ],
    ];
    let files = files(&output);
    for (file, expected) in files.iter().zip(&expected) {
        assert_eq!(file[..expected.len()], **expected, "{files:#?}");
    }
    assert_eq!(files.len(), expected.len(), "{files:#?}");

    let output = repository.git_with(
        &format!("'{SANU}' --json --width 40"),
        &["diff", "--cached"],
    );
    let files: Vec<Value> = lines(&output)
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let about = |file: &Value| {
        ["path", "status", "language"].map(|name| file[name].as_str().unwrap().to_string())
    };
    assert_eq!(about(&files[0]), ["cards.css", "changed", "css"]);
    assert_eq!(files[2]["formatting_only"], true);
    assert_eq!(about(&files[3]), ["new.css", "added", "css"]);
}

#[cfg(feature = "lang-markdown")]
#[test]
fn markdown_add_delete_and_rename_work_through_git() {
    let repo = Repository::new("markdown-git");
    repo.write("old.md", "# Title\n");
    repo.write("gone.markdown", "A deleted paragraph.\n");
    repo.commit();
    repo.git(&["mv", "old.md", "new.markdown"]);
    repo.git(&["rm", "gone.markdown"]);
    repo.write("added.md", "Words in a new paragraph.\n");
    repo.git(&["add", "added.md"]);
    let args = ["diff", "--cached", "--find-renames"];
    let display = text(&repo.git(&args));
    for header in [
        "added.md, new file",
        "gone.markdown, deleted",
        "old.md → new.markdown, renamed",
    ] {
        assert!(display.contains(header), "{display}");
    }
    let output = repo.git_with(&format!("'{SANU}' --json"), &args);
    let files: Vec<Value> = lines(&output)
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(files.len(), 3);
    for (file, status) in files.iter().zip(["added", "deleted", "renamed"]) {
        assert_eq!(file["status"], status);
        assert_eq!(file["language"], "markdown");
        assert!(file["as_written"].is_null());
    }
}
