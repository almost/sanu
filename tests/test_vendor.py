"""Run bin/vendor against a small upstream repository made for each test."""

import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

SANU = Path(__file__).resolve().parent.parent

# Settings that would change the patches or the files if the script let them.
HOSTILE_CONFIG = """
[user]
    name = Test
    email = test@example.com
[core]
    autocrlf = true
    hooksPath = {hooks}
[commit]
    gpgSign = true
[diff]
    noprefix = true
    mnemonicPrefix = true
    external = false
[format]
    signature = mine
    attach = true
[am]
    threeWay = true
"""

MANIFEST = """# A comment to keep.
[[vendored]]
name = "demo"
repo = "{repo}"
commit = "{commit}"  # and this one
version = "1.0"
licence = "MIT"
licence_files = [{{ path = "LICENSE", licence = "MIT" }}]
paths = ["LICENSE", "src"]
watch = ["main.txt"]
after_update = ["cargo test"]
why = '''
A trap for the rewriter:
commit = "{commit}"
'''
"""

LINES = [f"line {n}\n" for n in range(1, 21)]


class VendorTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.temp = Path(temp.name).resolve()
        hooks = self.temp / "hooks"
        hooks.mkdir()
        (hooks / "pre-commit").write_text("#!/bin/sh\nexit 1\n")
        (hooks / "applypatch-msg").write_text("#!/bin/sh\nexit 1\n")
        for hook in hooks.iterdir():
            hook.chmod(0o755)
        config = self.temp / "gitconfig"
        config.write_text(HOSTILE_CONFIG.format(hooks=hooks))
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(GIT_CONFIG_GLOBAL=str(config), GIT_CONFIG_NOSYSTEM="1", GIT_EDITOR="true")

        self.upstream = self.temp / "upstream"
        self.upstream.mkdir()
        self.git(self.upstream, "init", "-q", "-b", "main")
        for key, value in {"core.autocrlf": "false", "core.hooksPath": "/dev/null", "commit.gpgSign": "false"}.items():
            self.git(self.upstream, "config", key, value)
        (self.upstream / "src").mkdir()
        (self.upstream / "LICENSE").write_text("MIT, 2024\n")
        (self.upstream / "main.txt").write_text("main\n")
        (self.upstream / "src" / "a.txt").write_text("".join(LINES))
        (self.upstream / "src" / "crlf.txt").write_bytes(b"one\r\ntwo\r\n")
        (self.upstream / "src" / "run.sh").write_text("#!/bin/sh\n")
        (self.upstream / "src" / "run.sh").chmod(0o755)
        (self.upstream / "src" / "link").symlink_to("a.txt")
        self.first = self.upstream_commit("First")

        self.root = self.temp / "outer" / "sanu"
        (self.root / "imports").mkdir(parents=True)
        for name in ("bin", "lib"):
            shutil.copytree(SANU / name, self.root / name, ignore=shutil.ignore_patterns("__pycache__"))
        for name in (".gitignore", ".gitattributes"):
            shutil.copy(SANU / name, self.root / name)
        self.git(self.root.parent, "init", "-q")
        self.manifest = self.root / "imports" / "manifest.toml"
        self.manifest.write_text(MANIFEST.format(repo=self.upstream, commit=self.first))
        self.vendor_dir = self.root / "vendor" / "demo"
        self.work = self.root / ".work" / "edit" / "demo"

    def git(self, folder, *args):
        result = subprocess.run(["git", "-C", str(folder), *args], env=self.env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return result.stdout.strip()

    def upstream_commit(self, message):
        self.git(self.upstream, "add", "--all")
        self.git(self.upstream, "commit", "-q", "-m", message)
        return self.git(self.upstream, "rev-parse", "HEAD")

    def vendor(self, *args, fails=False):
        result = subprocess.run([sys.executable, str(self.root / "bin" / "vendor"), *args],
                                env=self.env, capture_output=True, text=True)
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode != 0, fails, output)
        self.assertNotIn("Traceback", output)
        return output

    def edit_line(self, folder, number, text):
        path = folder / "src" / "a.txt"
        lines = path.read_text().splitlines(keepends=True)
        lines[number - 1] = text + "\n"
        path.write_text("".join(lines))

    def commit_work(self, subject, body="Because the test needs it."):
        self.git(self.work, "add", "--all")
        self.git(self.work, "commit", "-q", "-m", subject, *(["-m", body] if body else []))

    def with_patches(self):
        """Give demo two patches: one changes line 10, the next adds a file and changes line 3."""
        self.vendor("edit", "demo")
        self.edit_line(self.work, 10, "ours")
        self.commit_work("Change line ten")
        (self.work / "Cargo.toml").write_text("[package]\n")
        self.edit_line(self.work, 3, "ours too")
        self.commit_work("[build] Add a Cargo.toml")
        self.vendor("continue", "demo")

    def state(self):
        """Everything a command may change, outside .work."""
        files = {}
        for folder in ("imports", "vendor"):
            for path in sorted((self.root / folder).rglob("*")):
                if path.is_symlink():
                    files[str(path)] = os.readlink(path)
                elif path.is_file():
                    files[str(path)] = (path.stat().st_mode, path.read_bytes())
        return files

    def entry(self):
        return tomllib.loads(self.manifest.read_text())["vendored"][0]

    def conflicting_update(self):
        self.with_patches()
        self.edit_line(self.upstream, 10, "theirs")
        commit = self.upstream_commit("Change the same line")
        before = self.state()
        output = self.vendor("update", "demo", commit, fails=True)
        self.assertEqual(self.state(), before)
        return commit, output

    def test_rebuild_and_check(self):
        self.with_patches()
        before = self.state()
        shutil.rmtree(self.vendor_dir)
        self.vendor("rebuild")
        self.assertEqual(self.state(), before)
        self.vendor("check")
        self.assertEqual(self.state(), before)
        self.assertEqual((self.vendor_dir / "src" / "crlf.txt").read_bytes(), b"one\r\ntwo\r\n")
        self.assertIn(b"line 1\nline 2\nours too\n", (self.vendor_dir / "src" / "a.txt").read_bytes())
        self.assertTrue(os.access(self.vendor_dir / "src" / "run.sh", os.X_OK))
        self.assertEqual(os.readlink(self.vendor_dir / "src" / "link"), "a.txt")
        self.assertFalse((self.vendor_dir / "main.txt").exists())

    def test_check_names_what_differs(self):
        self.vendor("rebuild", "demo")
        (self.vendor_dir / "src" / "a.txt").write_text("edited\n")
        (self.vendor_dir / "src" / "new.txt").write_text("extra\n")
        (self.vendor_dir / "src" / "crlf.txt").unlink()
        (self.vendor_dir / "src" / "run.sh").chmod(0o644)
        (self.root / "vendor" / "stray").mkdir()
        before = self.state()
        output = self.vendor("check", fails=True)
        for text in ("src/a.txt: contents changed", "src/new.txt: extra", "src/crlf.txt: missing",
                     "src/run.sh: mode or type changed", "vendor/stray: not in the manifest"):
            self.assertIn(text, output)
        self.assertEqual(self.state(), before)

    def test_check_finds_files_git_would_ignore_or_change(self):
        self.vendor("rebuild")
        (self.root.parent / ".gitignore").write_text("crlf.txt\n")
        (self.root / ".gitattributes").write_text("*.sh text\n")
        output = self.vendor("check", fails=True)
        self.assertIn("src/crlf.txt: ignored by git", output)
        self.assertIn("src/run.sh: the git attribute text is set", output)

    def test_upstream_gitattributes_do_not_change_the_bytes(self):
        (self.upstream / ".git" / "info" / "attributes").write_text("* -text\n")
        (self.upstream / "src" / ".gitattributes").write_text("*.txt text eol=crlf\n")
        commit = self.upstream_commit("Add attributes")
        self.vendor("update", "demo", commit)
        self.assertEqual((self.vendor_dir / "src" / "a.txt").read_bytes(), "".join(LINES).encode())
        self.assertEqual((self.vendor_dir / "src" / "crlf.txt").read_bytes(), b"one\r\ntwo\r\n")
        self.assertIn("src/a.txt: the git attribute text is set", self.vendor("check", fails=True))

    def test_check_finds_licence_files_that_do_not_match_the_list(self):
        (self.upstream / "src" / "Copying.lesser").write_text("LGPL\n")
        commit = self.upstream_commit("Add a licence")
        self.manifest.write_text(MANIFEST.format(repo=self.upstream, commit=commit)
                                 .replace('path = "LICENSE"', 'path = "src/NOTICE"'))
        self.vendor("rebuild")
        output = self.vendor("check", fails=True)
        self.assertIn("src/Copying.lesser: a licence file that `licence_files` does not list", output)
        self.assertIn("demo/LICENSE: a licence file", output)
        self.assertIn("src/NOTICE: in `licence_files`, but not", output)

    def test_update_by_tag_reports_what_changed(self):
        self.with_patches()
        (self.upstream / "LICENSE").write_text("MIT, 2025\n")
        (self.upstream / "other").mkdir()
        (self.upstream / "other" / "NOTICE.txt").write_text("notice\n")
        (self.upstream / "main.txt").write_text("".join(f"new {n}\n" for n in range(200)))
        self.edit_line(self.upstream, 18, "theirs")
        commit = self.upstream_commit("Second")
        self.git(self.upstream, "tag", "-a", "-m", "Second", "v2.0")
        output = self.vendor("update", "demo", "v2.0")
        for text in ("changed: LICENSE (IN THE PATHS WE TAKE)", "+MIT, 2025", "added: other/NOTICE.txt\n",
                     "main.txt", "too long to show", "vendor edit demo", "cargo test"):
            self.assertIn(text, output)
        self.assertIn("+new 199", next((self.root / ".work" / "reports").glob("*-watched.diff")).read_text())
        self.assertEqual(self.manifest.read_text(),
                         MANIFEST.format(repo=self.upstream, commit=self.first)
                         .replace(f'commit = "{self.first}"  #', f'commit = "{commit}"  #').replace('"1.0"', '"v2.0"'))
        text = (self.vendor_dir / "src" / "a.txt").read_text()
        self.assertTrue("theirs" in text and "ours\n" in text)
        self.vendor("check")

    def test_update_by_hash_takes_the_label_or_drops_the_old_one(self):
        (self.upstream / "extra.txt").write_text("extra\n")
        second = self.upstream_commit("Second")
        (self.upstream / "extra.txt").write_text("more\n")
        third = self.upstream_commit("Third")
        output = self.vendor("update", "demo", second[:10])
        self.assertIn("No licence changes", output)
        self.assertIn("No changes in the files we watch", output)
        self.assertEqual(self.entry()["commit"], second)
        self.assertNotIn("version", self.entry())
        self.vendor("update", "demo", third, "--version", "3.0")
        self.assertEqual((self.entry()["commit"], self.entry()["version"]), (third, "3.0"))

    def test_fetch_from_a_server_that_refuses_bare_hashes(self):
        (self.upstream / "extra.txt").write_text("extra\n")
        self.upstream_commit("Second")
        with open(self.env["GIT_CONFIG_GLOBAL"], "a") as config:
            config.write("[protocol]\n    version = 0\n")
        self.vendor("rebuild")
        self.vendor("check")

    def test_failed_patch_changes_nothing_then_continue_finishes(self):
        commit, output = self.conflicting_update()
        self.assertIn("The patch 0001-Change-line-ten.patch does not apply", output)
        self.assertIn("Files that failed:\n  src/a.txt\n", output)
        self.assertNotIn("hint:", output)
        self.assertNotIn("--skip", output)
        self.assertIn("git am or git rebase is still in progress", self.vendor("continue", "demo", fails=True))
        self.assertIn("already open", self.vendor("edit", "demo", fails=True))
        self.assertIn("already open", self.vendor("update", "demo", commit, fails=True))

        merge = subprocess.run(["git", "apply", "--3way", ".git/rebase-apply/patch"], cwd=self.work, env=self.env,
                               capture_output=True, text=True)
        path = self.work / "src" / "a.txt"
        # As the message says, "ours" is upstream.
        self.assertRegex(path.read_text(), r"<<<<<<< ours\ntheirs\n=======\nours\n>>>>>>> theirs\n", merge.stderr)
        path.write_text("".join(LINES).replace("line 10\n", "theirs and ours\n"))
        self.git(self.work, "add", "--all")
        self.git(self.work, "am", "--continue")
        self.vendor("continue", "demo")
        self.assertEqual(self.entry()["commit"], commit)
        self.assertIn("theirs and ours", (self.vendor_dir / "src" / "a.txt").read_text())
        self.assertTrue((self.vendor_dir / "Cargo.toml").exists())
        self.assertFalse(self.work.exists())
        self.vendor("check")

    def test_continue_refuses_unfinished_work(self):
        self.conflicting_update()
        self.git(self.work, "am", "--abort")
        self.assertIn("had 2 patches", self.vendor("continue", "demo", fails=True))
        self.vendor("abort", "demo")

        self.vendor("edit", "demo")
        (self.work / "new.txt").write_text("<<<<<<< ours\n=======\n>>>>>>> theirs\n")
        self.assertIn("not committed", self.vendor("continue", "demo", fails=True))
        self.commit_work("Add a file")
        self.assertIn("conflict markers", self.vendor("continue", "demo", fails=True))
        (self.work / "new.txt").write_text("new\n")
        self.git(self.work, "add", "--all")
        self.git(self.work, "commit", "-q", "--amend", "-m", "Add a file")
        self.assertIn("has no explanation", self.vendor("continue", "demo", fails=True))
        self.git(self.work, "commit", "-q", "--amend", "-m", "Add a file", "-m", "---\nlost")
        self.assertIn("would not give back", self.vendor("continue", "demo", fails=True))

    def test_edit_then_continue(self):
        self.with_patches()
        before = self.state()
        self.assertEqual(sorted(p.name for p in (self.root / "imports" / "demo").iterdir()),
                         ["0001-Change-line-ten.patch", "0002-build-Add-a-Cargo.toml.patch"])
        for patch in (self.root / "imports" / "demo").iterdir():
            self.assertIn("\nFrom: sanu <sanu@localhost>\n", patch.read_text())
        self.vendor("edit", "demo")
        self.vendor("continue", "demo")
        self.assertEqual(self.state(), before)

        output = self.vendor("edit", "demo")
        first = re.search(r"^  (\w+) Change line ten$", output, re.MULTILINE)[1]
        self.edit_line(self.work, 11, "ours as well")
        self.git(self.work, "add", "--all")
        self.git(self.work, "commit", "-q", "--fixup", first)
        self.assertIn("--autosquash", self.vendor("continue", "demo", fails=True))
        self.env["GIT_SEQUENCE_EDITOR"] = "true"
        self.git(self.work, "rebase", "-q", "-i", "--autosquash", "upstream")
        self.assertIn(f"  cd {self.root}\n", self.vendor("continue", "demo"))
        self.assertIn("+ours as well", (self.root / "imports" / "demo" / "0001-Change-line-ten.patch").read_text())
        self.vendor("check")

        self.vendor("edit", "demo")
        (self.work / "Cargo.toml").write_text("[package]\nname = 'demo'\n")
        self.git(self.work, "commit", "-q", "--all", "--amend", "--no-edit")
        self.vendor("continue", "demo")
        self.assertIn("name = 'demo'", (self.vendor_dir / "Cargo.toml").read_text())
        self.vendor("check")

    def test_manifest_fields(self):
        good = self.manifest.read_text()
        crate = '[[crate]]\nname = "x"\nlicence = "MIT"\nwhy = "Tests."\nversion = '
        for text, message in (
            (good.replace('licence = "MIT"\n', "", 1), "lacks: licence"),
            (good.replace("watch =", "wacth ="), "unknown fields: wacth"),
            (good.replace(f'commit = "{self.first}"  #', f'commit = "{self.first[:8]}"  #'), "full 40 hex"),
            (good.replace('"src"]', '"../src"]'), "plain path"),
            (good + crate + '"^1.2"\n', "version must be exact"),
        ):
            self.manifest.write_text(text)
            self.assertIn(message, self.vendor("check", fails=True))
        self.manifest.write_text(good + crate + '"1.2.0"\n')
        self.vendor("rebuild")


if __name__ == "__main__":
    unittest.main()
