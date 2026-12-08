"""Read imports/manifest.toml, whose format its own comments describe."""

import copy
import re
import tomllib
from pathlib import PurePosixPath

from upstream import Failure

COMMIT = re.compile(r"[0-9a-f]{40}")
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")
LABEL = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+/@-]*")
EXACT_VERSION = re.compile(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?")

VENDORED = {
    "name": str, "repo": str, "commit": str, "licence": str,
    "licence_files": list, "paths": list, "why": str,
}
VENDORED_OPTIONAL = {"version": str, "watch": list, "after_update": list}
CRATE = {"name": str, "licence": str, "why": str}
CRATE_OPTIONAL = {"version": str, "repo": str, "commit": str}
NOTICE = {"for": str, "what": str, "licence": str}
NOTICE_OPTIONAL = {"file": str, "text": str, "source": str, "in_doubt": str}


class Manifest:
    def __init__(self, root):
        self.path = root / "imports" / "manifest.toml"
        try:
            self.text = self.path.read_bytes().decode()
            self.data = tomllib.loads(self.text)
        except FileNotFoundError:
            raise Failure(f"There is no manifest at {self.path}")
        except ValueError as error:
            raise Failure(f"{self.path} is not valid TOML: {error}")
        unknown = sorted(set(self.data) - {"vendored", "crate", "notice"})
        if unknown:
            raise Failure(f"The manifest has unknown sections: {', '.join(unknown)}")
        self.vendored = self._section("vendored")
        self.crates = self._section("crate")
        self.notices = self._section("notice")
        for entry in self.vendored:
            _check_vendored(entry)
        for entry in self.crates:
            _check_crate(entry)
        for entry in self.notices:
            _check_notice(entry)
        _check_unique("vendored", [e["name"].lower() for e in self.vendored])
        _check_unique("crate", [f"{e['name']} {e.get('version') or e.get('commit')}" for e in self.crates])

    def _section(self, key):
        entries = self.data.get(key, [])
        if not isinstance(entries, list) or not all(isinstance(e, dict) for e in entries):
            raise Failure(f"Write each manifest entry under [[{key}]], with two brackets")
        return entries

    def entry(self, name):
        for entry in self.vendored:
            if entry["name"] == name:
                return entry
        known = ", ".join(e["name"] for e in self.vendored) or "none yet"
        raise Failure(f"The manifest has no vendored project called {name} (it has: {known})")

    def with_commit(self, name, commit, version):
        """Return the manifest's text with a new commit and version, and all else as it was."""
        wanted = copy.deepcopy(self.data)
        entry = next(e for e in wanted["vendored"] if e["name"] == name)
        old = dict(entry)
        entry["commit"] = commit
        text = self._replace(self.text, r"^([ \t]*commit[ \t]*=[ \t]*)[\"']" + old["commit"] + "[\"']",
                             rf'\g<1>"{commit}"', wanted)
        if version == old.get("version"):
            return text
        if version is None:
            del entry["version"]
            return self._replace(text, r"^[ \t]*version[ \t]*=.*\n?", "", wanted)
        entry["version"] = version
        if "version" in old:
            return self._replace(text, r"^([ \t]*version[ \t]*=[ \t]*)(\"[^\"\n]*\"|'[^'\n]*')",
                                 rf'\g<1>"{version}"', wanted)
        return self._replace(text, r"^([ \t]*)commit[ \t]*=.*\n", rf'\g<0>\g<1>version = "{version}"\n', wanted)

    def _replace(self, text, pattern, replacement, wanted):
        # Other entries, or the text of a `why`, can hold a line that looks the
        # same, so take the one that gives the data we want.
        for match in re.finditer(pattern, text, re.MULTILINE):
            edited = text[:match.start()] + match.expand(replacement) + text[match.end():]
            try:
                if tomllib.loads(edited) == wanted:
                    return edited
            except tomllib.TOMLDecodeError:
                pass
        raise Failure(f"Cannot rewrite {self.path}: put `commit` and `version` on lines of their own")


def _check_unique(section, keys):
    for key in keys:
        if keys.count(key) > 1:
            raise Failure(f"The manifest has more than one [[{section}]] entry for {key}")


def _check_fields(entry, required, optional, where):
    missing = sorted(set(required) - set(entry))
    if missing:
        raise Failure(f"{where} lacks: {', '.join(missing)}")
    unknown = sorted(set(entry) - set(required) - set(optional))
    if unknown:
        raise Failure(f"{where} has unknown fields: {', '.join(unknown)}")
    for field, value in entry.items():
        kind = required.get(field) or optional[field]
        if not isinstance(value, kind):
            raise Failure(f"{where}: {field} must be a {'string' if kind is str else 'list'}")
        if kind is str and not value.strip():
            raise Failure(f"{where}: {field} is empty")


def _check_source(entry, where):
    if "commit" in entry and not COMMIT.fullmatch(entry["commit"]):
        raise Failure(f"{where}: commit must be the full 40 hex digits, in lower case")
    if entry.get("repo", "").startswith("-"):
        raise Failure(f"{where}: repo must not start with a hyphen")


def _check_paths(paths, where):
    for path in paths:
        if not isinstance(path, str) or not path:
            raise Failure(f"{where} must hold paths as strings")
        if path != "." and (str(PurePosixPath(path)) != path or path.startswith("/") or ".." in path.split("/")):
            raise Failure(f"{where}: write {path!r} as a plain path from the top of the upstream "
                          "repository, with no slash at either end")
        if paths.count(path) > 1:
            raise Failure(f"{where} lists {path} twice")


def _check_vendored(entry):
    where = f"The manifest entry for vendored project {entry.get('name', '(no name)')}"
    _check_fields(entry, VENDORED, VENDORED_OPTIONAL, where)
    if not NAME.fullmatch(entry["name"]):
        raise Failure(f"{where}: name may hold only letters, digits, dots, hyphens and underscores")
    _check_source(entry, where)
    if "version" in entry and not LABEL.fullmatch(entry["version"]):
        raise Failure(f"{where}: version must be a plain label such as 1.2.0")
    for field in ("paths", "licence_files"):
        if not entry[field]:
            raise Failure(f"{where}: {field} is empty")
    _check_paths(entry["paths"], f"{where}, paths")
    _check_paths(entry.get("watch", []), f"{where}, watch")
    for item in entry["licence_files"]:
        if not isinstance(item, dict):
            raise Failure(f"{where}: write each of licence_files as {{ path = \"...\", licence = \"...\" }}")
        _check_fields(item, {"path": str, "licence": str}, {}, f"{where}, licence_files")
    _check_paths([item["path"] for item in entry["licence_files"]], f"{where}, licence_files")
    if not all(isinstance(command, str) for command in entry.get("after_update", [])):
        raise Failure(f"{where}: after_update must hold commands as strings")


def _check_crate(entry):
    where = f"The manifest entry for crate {entry.get('name', '(no name)')}"
    _check_fields(entry, CRATE, CRATE_OPTIONAL, where)
    if ("version" in entry) == ("commit" in entry) or ("commit" in entry) != ("repo" in entry):
        raise Failure(f"{where} needs either version, or repo and commit")
    _check_source(entry, where)
    if "version" in entry and not EXACT_VERSION.fullmatch(entry["version"]):
        raise Failure(f"{where}: version must be exact, such as 1.2.0")


def _check_notice(entry):
    where = f"The manifest's notice for {entry.get('for', '(nothing)')}"
    _check_fields(entry, NOTICE, NOTICE_OPTIONAL, where)
    if ("file" in entry) == ("text" in entry) or ("text" in entry) != ("source" in entry):
        raise Failure(f"{where} needs either file, or text and source")
    _check_paths([entry.get("file") or entry["text"]], where)
    if "text" in entry and not entry["text"].startswith("licences/"):
        raise Failure(f"{where}: keep the text in licences/")
