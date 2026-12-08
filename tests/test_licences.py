"""Run bin/licences on small workspaces, with the real deny.toml and tools.

The crates from crates.io that some tests name are ones sanu uses, so Cargo has
them once `bin/licences check` has run, and the tests need no network.
"""

import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

SANU = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(SANU / "lib"))

from release import ALLOWS, choices, release
from upstream import Failure

VENDORED = """
[[vendored]]
name = "other"
repo = "https://example.com/other"
commit = "0123456789012345678901234567890123456789"
licence = "{licence}"
licence_files = [{{ path = "LICENSE", licence = "{licence}" }}]
paths = ["."]
why = "A test."
"""

STRSIM = """
[[crate]]
name = "strsim"
version = "0.11.1"
licence = "{licence}"
why = "A test."
"""


class CheckTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        shutil.copy(SANU / "rust-toolchain.toml", self.root)
        self.write("Cargo.toml", '[workspace]\nresolver = "3"\nmembers = ["crates/*", "vendor/*"]\n')
        self.write("vendor/README", "")

    def write(self, path, text):
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        (self.root / path).write_text(text)

    def package(self, path, extra="", dependencies=""):
        self.write(f"{path}/Cargo.toml", f'[package]\nname = "{Path(path).name}"\nversion = "1.0.0"\n'
                                         f'edition = "2021"\n{extra}\n[dependencies]\n{dependencies}\n')
        self.write(f"{path}/src/lib.rs", "")

    def workspace(self, dependencies="", manifest="", ours='license = "MIT"\n'):
        self.package("crates/ours", ours + "publish = false", dependencies)
        self.write("imports/manifest.toml", manifest)
        self.cargo("generate-lockfile")

    def vendor(self, licence, extra=""):
        """A project in vendor/, with a licence in its Cargo.toml unless that is None."""
        self.package("vendor/other", (f'license = "{licence}"\n' if licence else "") + extra)
        self.write("vendor/other/LICENSE", "Copyright 2020 Someone\n")
        self.workspace('other = { path = "../../vendor/other" }', VENDORED.format(licence=licence or "MIT"))

    def cargo(self, *args):
        subprocess.run(["cargo", "--offline", *args], cwd=self.root, check=True, capture_output=True)

    def licences(self, command):
        return subprocess.run([sys.executable, SANU / "bin" / "licences", "--root", self.root, command],
                              capture_output=True, text=True, env={**os.environ, "CARGO_NET_OFFLINE": "true"})

    def assert_fails(self, *messages, command="check"):
        result = self.licences(command)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        for message in messages:
            self.assertIn(message, result.stderr)

    def assert_passes(self):
        self.assertEqual(self.licences("notices").returncode, 0)
        result = self.licences("check")
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def test_no_licence_fails(self):
        self.vendor(None)
        self.assert_fails("cargo-deny failed", "other = 1.0.0", "unlicensed", "ask the maintainer")

    def test_licence_that_forbids_commercial_use_fails(self):
        self.vendor("CC-BY-NC-4.0")
        self.assert_fails("cargo-deny failed", "CC-BY-NC-4.0", "ask the maintainer")

    def test_gpl_3_passes(self):
        self.vendor("GPL-3.0-only")
        output = self.assert_passes()
        self.assertIn("A release would have to be GPL-3.0.", output)
        self.assertIn("because of other (GPL-3.0-only)", output)

    def test_vendored_crate_cannot_hide_as_private(self):
        self.vendor(None, "publish = false")
        self.assert_fails("cargo-deny failed", "other = 1.0.0", "unlicensed")

    def test_our_crate_without_a_licence_fails(self):
        self.workspace(ours="")
        self.assert_fails("cargo-deny failed", "ours = 1.0.0", "unlicensed")

    def test_every_crate_in_crates_needs_a_licence(self):
        self.workspace()
        self.package("crates/newer", "publish = false")
        self.cargo("generate-lockfile")
        self.assert_fails("cargo-deny failed", "newer = 1.0.0", "unlicensed")

    def test_our_licensed_crate_passes(self):
        self.workspace()
        self.assert_passes()

    def test_vendored_crate_needs_a_manifest_entry(self):
        self.vendor("MIT")
        self.write("imports/manifest.toml", "")
        self.assert_fails("other is at")

    def test_crate_missing_from_manifest_fails(self):
        self.workspace('strsim = "=0.11.1"')
        self.assert_fails("ours needs strsim 0.11.1, which the manifest lacks")

    def test_crate_not_pinned_exactly_fails(self):
        self.workspace('strsim = "0.11.1"', STRSIM.format(licence="MIT"))
        self.assert_fails("ours needs strsim ^0.11.1, which is not exact")

    def test_dev_dependency_counts_as_direct(self):
        self.workspace('[dev-dependencies]\nstrsim = "=0.11.1"')
        self.assert_fails("ours needs strsim 0.11.1, which the manifest lacks")

    def test_other_licence_in_manifest_fails(self):
        self.workspace('strsim = "=0.11.1"', STRSIM.format(licence="ISC"))
        self.assert_fails("strsim 0.11.1 says ISC, but Cargo says MIT")

    def test_manifest_entry_that_nothing_uses_fails(self):
        self.workspace("", STRSIM.format(licence="MIT"))
        self.assert_fails("[[crate]] entry for strsim 0.11.1, which no Cargo.toml asks for")

    def test_crate_without_its_own_text_fails(self):
        self.workspace('tree-sitter-typescript = "=0.23.2"')
        self.assert_fails("No licence text of their own for: ", "tree-sitter-typescript 0.23.2 (MIT)", command="notices")

    def test_out_of_date_notices_fail(self):
        self.workspace('strsim = "=0.11.1"', STRSIM.format(licence="MIT"))
        self.assert_fails("THIRD-PARTY-NOTICES.txt is out of date")
        self.assertIn("Any licence would do", self.assert_passes())
        notices = self.root / "THIRD-PARTY-NOTICES.txt"
        text = notices.read_text()
        self.assertIn("strsim 0.11.1\nFrom: https://crates.io/crates/strsim/0.11.1\n", text)
        self.assertIn("Copyright (c) 2015 Danny Guo", text)
        self.assertNotIn(str(Path.home()), text)
        notices.write_text(text + "\n")
        self.assert_fails("THIRD-PARTY-NOTICES.txt is out of date")


class ReleaseTest(unittest.TestCase):
    def test_verdicts(self):
        any_licence, gpl2, gpl3, agpl3 = ("Any licence would do, with the notices file.", "have to be GPL-2.0.",
                                          "have to be GPL-3.0.", "have to be AGPL-3.0.")
        for licences, verdict in [
            ([], any_licence),
            (["MIT", "Apache-2.0", "BSD-3-Clause AND Zlib"], any_licence),
            (["MIT/Apache-2.0"], any_licence),
            (["GPL-3.0-only OR MIT"], any_licence),
            (["LicenseRef-odd OR MIT"], any_licence),
            (["LGPL-3.0-only", "MIT"], "give out the source"),
            (["MIT", "GPL-3.0-or-later", "Apache-2.0"], gpl3),
            (["GPL-2.0-only", "MIT"], gpl2),
            (["GPL-2.0-only", "MIT OR Apache-2.0"], gpl2),
            (["GPL-2.0-only", "Apache-2.0 WITH LLVM-exception"], gpl2),
            (["GPL-2.0-or-later", "Apache-2.0"], gpl3),
            (["LGPL-2.1-or-later", "GPL-3.0-only"], gpl3),
            (["GPL-3.0-only", "AGPL-3.0-only"], agpl3),
            (["MIT AND (GPL-3.0-only OR AGPL-3.0-only)"], gpl3),
        ]:
            with self.subTest(licences=licences):
                good, lines = release([(f"p{n}", licence) for n, licence in enumerate(licences)])
                self.assertTrue(good, lines)
                self.assertIn(verdict, lines[0])

    def test_sets_that_cannot_go_together(self):
        for licences in (["GPL-2.0-only", "Apache-2.0"], ["GPL-3.0-only", "MIT", "GPL-2.0-only"],
                         ["LGPL-3.0-or-later", "GPL-2.0-only"], ["AGPL-3.0-only", "GPL-2.0-only"]):
            with self.subTest(licences=licences):
                good, lines = release([(licence, licence) for licence in licences])
                self.assertFalse(good)
                self.assertIn("No release is possible: ", lines[0])
                for licence in licences:
                    (self.assertNotIn if licence == "MIT" else self.assertIn)(f"{licence} ({licence})", lines[0])
        good, lines = release([("one", "GPL-2.0-only AND Apache-2.0")])
        self.assertFalse(good)
        self.assertIn("one: ", lines[0])

    def test_names_the_cause(self):
        _, lines = release([("free", "MIT"), ("strict", "GPL-3.0-only")])
        self.assertEqual(lines[1:], ["  because of strict (GPL-3.0-only)"])

    def test_unknown_licence(self):
        for licence in ("CC-BY-NC-4.0", "MIT AND LicenseRef-odd", "GPL-2.0-only WITH Classpath-exception-2.0"):
            with self.subTest(licence=licence):
                good, lines = release([("free", "MIT"), ("odd", licence)])
                self.assertFalse(good)
                self.assertIn(f"odd: we have no rule for {licence}", lines[0])

    def test_expressions(self):
        self.assertEqual(choices("A OR B AND C"), [{"A"}, {"B", "C"}])
        self.assertEqual(choices("(A OR B) AND C WITH D"), [{"A", "C WITH D"}, {"B", "C WITH D"}])
        for wrong in ("", "A AND", "(A", "A)", "A B", "OR A"):
            with self.subTest(wrong=wrong), self.assertRaises(Failure):
                choices(wrong)

    def test_knows_every_licence_we_allow(self):
        allow = tomllib.loads((SANU / "deny.toml").read_text())["licenses"]["allow"]
        self.assertEqual(set(allow) - ALLOWS.keys(), set())


if __name__ == "__main__":
    unittest.main()
