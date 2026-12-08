"""Run git the same way whatever the user's settings, and fetch upstream commits."""

import os
import re
import subprocess

# The user's own settings apply only where they help: reaching a server, and
# asking what their git would ignore.
KEPT_WITH_USER_CONFIG = ("GIT_CONFIG", "GIT_SSH", "GIT_SSL", "GIT_ASKPASS", "GIT_PROXY", "GIT_HTTP")

# .git/info/attributes beats any .gitattributes that upstream ships.
NEUTRAL_ATTRIBUTES = ("* -text -ident -filter !eol !working-tree-encoding !diff !merge !whitespace"
                      " !conflict-marker-size\n")


class Failure(Exception):
    """Something the user must act on. The message is all they see."""


class Repo:
    """A git repository: bare (no work tree), or the one around a folder (no git_dir)."""

    def __init__(self, git_dir=None, work_tree=None):
        self.git_dir = git_dir
        self.work_tree = work_tree

    def run(self, *args, input=None, ok=(0,), user_config=False):
        command = ["git"]
        # Name both, so that a damaged repository in .work can never make git
        # act on the repository that holds it.
        if self.work_tree:
            command += ["-C", str(self.work_tree)]
        if self.git_dir:
            command.append(f"--git-dir={self.git_dir}")
            if self.work_tree:
                command.append(f"--work-tree={self.work_tree}")
        result = subprocess.run(command + list(args), input=input, capture_output=True,
                                env=git_environment(user_config))
        if ok and result.returncode not in ok:
            raise Failure(f"git {args[0]} failed:\n{result.stderr.decode(errors='replace').strip()}")
        return result

    def text(self, *args, **options):
        return self.run(*args, **options).stdout.decode(errors="replace").strip()

    def has_commit(self, commit):
        return self.run("cat-file", "-e", commit + "^{commit}", ok=None).returncode == 0

    def tree(self, revision):
        """Return {path: (mode, blob hash)} for every file at a revision."""
        files = {}
        for line in self.run("ls-tree", "-r", "-z", "--full-tree", revision).stdout.split(b"\0")[:-1]:
            fields, path = line.split(b"\t", 1)
            mode, _, blob = fields.decode().split()
            files[os.fsdecode(path)] = (mode, blob)
        return files

    def blobs(self, hashes):
        """Return {hash: bytes}."""
        hashes = list(hashes)
        out = self.run("cat-file", "--batch", input="".join(h + "\n" for h in hashes).encode()).stdout
        found, start = {}, 0
        for blob in hashes:
            end = out.index(b"\n", start)
            header = out[start:end].split()
            if len(header) != 3:
                raise Failure(f"The repository at {self.git_dir} lacks object {blob}")
            size = int(header[2])
            found[blob] = out[end + 1:end + 1 + size]
            start = end + size + 2
        return found


def git_environment(user_config=False):
    kept = KEPT_WITH_USER_CONFIG if user_config else ()
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") or k.startswith(kept)}
    env.update(LC_ALL="C", GIT_TERMINAL_PROMPT="0",
               GIT_COMMITTER_NAME="vendor", GIT_COMMITTER_EMAIL="vendor@localhost")
    if not user_config:
        env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    return env


def new_repo(path, bare=False):
    path.mkdir(parents=True, exist_ok=True)
    Repo(work_tree=path).run("init", "-q", "--template=", "-b", "work", *(["--bare"] if bare else []), ".")
    repo = Repo(path) if bare else Repo(path / ".git", path)
    repo.run("config", "gc.auto", "0")
    (repo.git_dir / "info").mkdir(exist_ok=True)
    (repo.git_dir / "info" / "attributes").write_text(NEUTRAL_ATTRIBUTES)
    return repo


def upstream_repo(root, name):
    """Return our bare copy of what we have fetched from upstream so far."""
    path = root / ".work" / "upstream" / name
    return Repo(path) if (path / "info" / "attributes").exists() else new_repo(path, bare=True)


def fetch(root, entry, commit):
    """Return the upstream repository, holding at least this commit."""
    repo = upstream_repo(root, entry["name"])
    if repo.has_commit(commit):
        return repo
    repo.run("fetch", "-q", "--no-tags", "--depth=1", "--", entry["repo"], f"{commit}:refs/vendor/{commit}",
             ok=None, user_config=True)
    if not repo.has_commit(commit):
        # Some servers only give out the commits that a branch or tag names.
        _fetch_all(repo, entry)
    if not repo.has_commit(commit):
        raise Failure(f"{entry['repo']} has no commit {commit}")
    return repo


def _fetch_all(repo, entry):
    shallow = repo.text("rev-parse", "--is-shallow-repository") == "true"
    repo.run("fetch", "-q", *(["--unshallow"] if shallow else []), "--", entry["repo"],
             "+refs/heads/*:refs/heads/*", "+refs/tags/*:refs/tags/*", user_config=True)


def resolve(root, entry, wanted):
    """Turn a tag, branch, full or short hash into (full commit, tag or None)."""
    repo = upstream_repo(root, entry["name"])
    if re.fullmatch(r"[0-9a-f]{40}", wanted):
        fetch(root, entry, wanted)
        return repo.text("rev-parse", wanted + "^{commit}"), None
    tag, branch = f"refs/tags/{wanted}", f"refs/heads/{wanted}"
    listing = repo.text("ls-remote", "--", entry["repo"], tag, tag + "^{}", branch, user_config=True)
    refs = dict(reversed(line.split("\t", 1)) for line in listing.splitlines())
    if tag in refs:
        return refs.get(tag + "^{}", refs[tag]), wanted
    if branch in refs:
        return refs[branch], None
    if re.fullmatch(r"[0-9a-f]{4,39}", wanted):
        _fetch_all(repo, entry)
        found = repo.run("rev-parse", "--verify", "-q", wanted + "^{commit}", ok=None)
        if found.returncode == 0:
            return found.stdout.decode().strip(), None
    raise Failure(f"{entry['repo']} has no tag, branch or single commit called {wanted}")


def taken(path, paths):
    """Whether a path is one of these files, or inside one of these folders."""
    return any(p == "." or path == p or path.startswith(p + "/") for p in paths)


def write_files(repo, files, folder):
    """Write the files of a tree, as Repo.tree gives them, into a new folder."""
    contents = repo.blobs({blob for _, blob in files.values()})
    folder.mkdir(parents=True)
    for path, (mode, blob) in files.items():
        target = folder / path
        target.parent.mkdir(parents=True, exist_ok=True)
        if mode == "120000":
            os.symlink(os.fsdecode(contents[blob]), target)
            continue
        try:
            with open(target, "xb") as file:
                file.write(contents[blob])
        except FileExistsError:
            raise Failure(f"{path} has the same name as another file on a disk that ignores case")
        target.chmod(0o755 if mode == "100755" else 0o644)
