# Šanû

*Say it “sha-NOO” (/ʃaˈnuː/). It is Akkadian for “to change”.*

> A note from Tom: I vibe coded Šanû with Claude and Codex; I contributed the idea
> and some feedback. I make no promises about it, but I am finding it useful!

Šanû is a diff tool for source code that knows the syntax. It does three things
that a line diff cannot:

- **It re-formats both sides the same way.** Ruff (for Python), Biome (for
  TypeScript, JavaScript and CSS) or Šanû's own code (for Rust, HTML, JSON and
  TOML) lays out both files at the width of your terminal or demo pane. A change of layout alone shows as no
  change at all. Long lines wrap to fit, and both sides wrap the same way.
- **It matches the syntax trees.** A copy of [difftastic](https://github.com/Wilfred/difftastic)'s
  matcher, kept in `vendor/difftastic/`, works out which tokens are the same on
  both sides. Šanû then marks only the tokens that changed, not whole lines.
- **It shows moves.** A function or a block that went to another place in the file
  shows as moved, with what changed on the way marked inside it.

It comes as a command, `sanu`, that works with git; as a JSON format and a
long-running `sanu serve` for programs; as Rust crates; and as WebAssembly for the
browser.

**Try it in your browser:** [the demo](https://almost.github.io/sanu/)
runs the same code as WebAssembly, on examples or on your own files.

## Built on

Šanû did not invent structural diffs. [Difftastic](https://github.com/Wilfred/difftastic),
by Wilfred Hughes, showed how well a diff can work when it reads the syntax, and
Šanû uses a copy of its matcher to pair up the tokens on each side. Nor are its
other ideas new. [SemanticDiff](https://semanticdiff.com/) hides changes of
formatting and finds moved code; [GumTree](https://github.com/GumTreeDiff/gumtree)
and [ydiff](https://github.com/yinwang0/ydiff) find moves in syntax trees; and git
marks moved lines with
[`--color-moved`](https://git-scm.com/docs/git-diff#Documentation/git-diff.txt---color-movedltmodegt).
Šanû puts these together: it lays out both sides at the width you have, with Ruff,
Biome or a formatter of its own, then matches the tokens and marks moves. It also relies on
[tree-sitter](https://tree-sitter.github.io/) and its grammars to parse,
[Ruff](https://github.com/astral-sh/ruff) to lay out Python,
[Biome](https://biomejs.dev/) to lay out TypeScript, JavaScript and CSS,
[rust-analyzer](https://rust-analyzer.github.io/)'s parser to check Rust, and,
when you turn Markdown on, [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark)
to read it. Our thanks to all of them. `THIRD-PARTY-NOTICES.txt` lists every project Šanû uses.

## Languages

| Language | Name | Extensions | Laid out by |
|---|---|---|---|
| Rust | `rust` | `.rs` | Šanû |
| Python | `python` | `.py`, `.pyi` | Ruff |
| TypeScript | `typescript` | `.ts`, `.mts`, `.cts` | Biome |
| TSX | `tsx` | `.tsx` | Biome |
| HTML and Django templates | `html` | `.html`, `.htm` | Šanû |
| JavaScript | `javascript` | `.js`, `.mjs`, `.cjs` | Biome |
| JSX | `jsx` | `.jsx` | Biome |
| TOML | `toml` | `.toml` | Šanû |
| CSS | `css` | `.css` | Biome |
| JSON | `json` | `.json` | Šanû |

`sanu languages --json` prints this list, in this order. The language comes from
the extension of the new file, or of the old one when the new one has none, and
case does not matter. Šanû reads other languages too, which a default build leaves
out: see [More languages](#more-languages).

How each is laid out:

- **Rust**: Šanû's own formatter (`crates/format`) lays it out, much as rustfmt does
  at width 100 and above, with an indent of 2 below 100 and more breaks to fit a
  narrow width. It ignores the project's rustfmt.toml. If the formatter cannot
  read the file or the token walk refuses its layout, Šanû shows the source as
  written, with token marks and a reason. The command, `sanu serve` and the
  WebAssembly build run the same code, and `bin/wasm-parity` checks that they
  give the same bytes at widths 24, 40, 100 and 120. rustfmt is gone from Šanû:
  nothing in the command, `sanu serve` or the browser build uses it. Only
  `bin/format-compare rust` runs the stable toolchain's `rustfmt` (add it with
  `rustup component add rustfmt`), as an outside reference for the tests.
- **JavaScript**: `.js` is a module that may hold JSX, `.mjs` a plain module and
  `.cjs` a script. `.jsx` is a module with JSX.
- **HTML and Django templates**: a start tag that is too long wraps at the spaces
  between its attributes. Text, end tags and the space between tags stay as
  written. So does a tag with `{% %}` among its attributes, as a wrap could change
  what the template means. Šanû marks changed words (`words` in the JSON's
  `matched_by`), so a change to one Django filter marks only that filter.
- **JSON**: Šanû's own printer moves only the spaces and line breaks between
  tokens, and keeps the spelling of every key, string and number, so `"\u0061"`
  against `"a"` is a change. JSON with comments or a trailing comma, and an empty
  `.json` file, is a syntax error and shows as written. Šanû then matches its
  tokens with the plain token diff (`plain_tokens` in `matched_by`), not with
  difftastic, whose grammar accepts some of those errors.
- **TOML**: arrays wrap to fit the width, and each string stays as written. Šanû
  marks changes to dotted keys and values, and finds moves of tables, entries of
  arrays of tables, and runs of three or more key lines.
- **CSS**: Biome lays it out, and Šanû puts back the spelling of each token as
  written, such as quotes, the case of a hex colour and the form of a number. A
  file with syntax that Šanû cannot check, such as an at-rule it does not know,
  shows as written.

Any other file, and a file with a syntax error, is shown as its author wrote it,
with a line that says why. Šanû still marks the words that changed in it. A binary
file is not shown.

### More languages

Šanû also reads the ten languages below. They are newer and less tested than the
ten above, so a default build leaves them out, and their files show as plain text
just as a file with an unknown extension does. The release binaries and the demo
have the core ten only. A Cargo feature turns each one on, and `all-languages`
turns on all of them:

```
cargo install --locked --path crates/cli --features all-languages
cargo install --locked --path crates/cli --features lang-go,lang-markdown
```

| Language | Name | Extensions | Feature |
|---|---|---|---|
| Markdown | `markdown` | `.md`, `.markdown` | `lang-markdown` |
| Go | `go` | `.go` | `lang-go` |
| PHP | `php` | `.php`, `.phtml` | `lang-php` |
| Ruby | `ruby` | `.rb`, `.rake`, `.gemspec` | `lang-ruby` |
| C | `c` | `.c` | `lang-c` |
| C++ | `cpp` | `.cpp`, `.cc`, `.cxx`, `.c++`, `.h`, `.hpp`, `.hh`, `.hxx`, `.ipp`, `.tcc` | `lang-cpp` |
| Java | `java` | `.java` | `lang-java` |
| C# | `csharp` | `.cs` | `lang-csharp` |
| Swift | `swift` | `.swift` | `lang-swift` |
| Kotlin | `kotlin` | `.kt`, `.kts` | `lang-kotlin` |

`lang-cpp` brings `lang-c` with it, as a `.h` file can be either. The same
features are on the `sanu`, `sanu-json` and `sanu-wasm` crates.
`sanu languages --json` lists a language you turned on with `viewers` off
(`as-written` for Markdown), as a sign to programs that embed Šanû that it has
had less use.

- **Markdown**: paragraphs wrap, including those in lists and quotes. Šanû marks
  changes to words, markup and link destinations. Code blocks, tables and headings
  keep their layout. Each side keeps its original lines if wrapping changes how the
  Markdown parses.
- **Java**: Šanû keeps each line as written when it fits, and wraps a longer
  one at its outermost brackets first. At one depth it breaks after the commas
  of an argument, parameter or initialiser list, else after a binary operator
  such as `&&`, else before the `.` of each call in a chain such as a
  builder's. Strings, characters and text blocks stay whole, with the
  indentation of a text block's lines and closing delimiter. A `\u` escape
  outside a string shows the file as written, as Java reads it before its tokens
  and comments. Changing only spaces, indentation and line breaks counts as
  formatting only; moving a comment to another line does not.
- **Go, PHP, Ruby, C, C++, Swift and Kotlin**: Šanû reads each through its
  Tree-sitter grammar and lays it out with the same engine as Java. It keeps
  each line as written when it fits, and wraps a longer one only where the
  language lets a line break. Every token keeps its spelling, and two layouts
  must give the same syntax tree, so a line break or space that changes what the
  code means counts as an edit. A file the grammar cannot read, or a feature a
  note below names, shows as written, with token marks and a reason.
- **Go**: a line breaks only after a comma, an opening bracket, a binary
  operator or an assignment's sign, as Go ends a statement at a line break after
  an identifier, a literal or a closing bracket. A list keeps its last element on
  its closing bracket's line. Strings, raw strings and runes stay whole.
  Build constraints, `//go:` and cgo directives and the cgo preamble stay as
  written, and a file with a `//line` directive shows as written.
- **PHP**: each stretch of template outside the tags is one token, kept byte for
  byte. PHP that shares a line with template text stays as written, and the rest
  wraps. Strings, heredocs and nowdocs stay whole. A file with
  `__halt_compiler()` shows as written.
- **Ruby** (`.rb`, `.rake`, `.gemspec`): a line breaks only after an operator, a
  comma or an opening bracket, and before the `.` or `&.` of a call chain. A
  space that changes a meaning, as in `foo -1` against `foo - 1`, is an edit. A
  heredoc keeps every byte, and its opening line never breaks. Magic comments
  stay on their lines, and the data after `__END__` stays as written.
- **C**: argument, parameter and initialiser lists wrap at their commas, and
  long expressions after their operators. Strings and characters stay whole.
  Every preprocessor directive stays whole and alone on its lines. So do the
  arguments of a call that may be a macro (a name in capitals, or one that a
  `#define` in the file gives). Code in every `#if` branch is read as code, so a
  file the grammar cannot read, as with macros used as types or statement heads,
  shows as written.
- **C++**: the same rules as C, with template lists wrapped at their commas, call
  chains broken before `.` or `->`, and raw strings kept whole. No line breaks
  between two closing angle brackets, and a space between them counts as an
  edit, as `a<b>>c` can read as a template or a shift.
- **Headers**: a `.h` file starts as C++. It becomes C when the C++ grammar
  rejects a side and the C grammar accepts every side. If neither does, it stays
  C++ and shows as written. Forcing a language with a name overrides this.
- **C#**: Šanû's own formatter (`crates/format`) reads Tree-sitter nodes and lays them
  out with Ruff's document printer. Its rules follow CSharpier's style, sort
  runs of using directives and fit lists and expressions to the available
  width. It keeps literal text and directive headers, and honours
  `// csharpier-ignore` and `// csharpier-ignore-start` / `// csharpier-ignore-end`.
  The command, `sanu serve` and a WebAssembly build with `lang-csharp` all use
  the same formatter. Šanû checks the result and maps it back to the original
  lines. If it cannot parse the input or verify the layout, it shows the file as
  written with a reason.
  [CSharpier comparison and differences](crates/format/differences/csharp.md).
- **Swift**: a space or its absence round an operator means something, so the
  printer never breaks where there is no space, and a change there is an edit. A
  line breaks only after an opening bracket or a comma in a list, after an infix
  operator or a declaration's `=`, and before the `.` of a call chain. Strings,
  multiline strings and extended-delimiter strings stay whole. Every `#if`
  branch is read, and one the grammar cannot read shows the file as written.
- **Kotlin** (`.kt`, `.kts`): a line breaks only after an opening bracket or a
  comma in a list, after a binary operator, and before the `.` or `?.` of a call
  chain. Strings with their templates, and triple-quoted strings, stay whole. A
  newline that comes or goes anywhere else shows the file as written.

## Install

You need git, a C compiler (the grammars are C) and Rust through
[rustup](https://rustup.rs). `rust-toolchain.toml` pins the Rust version, and
rustup installs it the first time you build here.

```
git clone https://github.com/almost/sanu.git
cd sanu
cargo install --locked --path crates/cli
```

That puts `sanu` in `~/.cargo/bin`. `sanu --version` gives the version and the
commit it was built from.

Or download a binary from the GitHub Releases page. Each release has a
`sanu-<tag>-<target>.tar.gz` for `x86_64-unknown-linux-gnu`,
`aarch64-unknown-linux-gnu`, `aarch64-apple-darwin` and `x86_64-apple-darwin`, with a
`.sha256` file beside it. The archive holds `sanu`, `LICENSE`,
`THIRD-PARTY-NOTICES.txt` and this README.

## The command

```
sanu [OPTIONS] OLD NEW
sanu serve
sanu languages --json
```

`/dev/null` stands for a file that is not there, so `sanu /dev/null new.py` shows an
added file.

| Option | Does |
|---|---|
| `--width N` | Lays the code out at N columns a side, from 1 to 320. Line numbers and signs come on top. You get two sides when both fit in the terminal at that width, and one column if not |
| `--color WHEN` | `always`, `never` or `auto`. `auto` is the default: colour in a terminal and in git's pager, unless `NO_COLOR` is set |
| `--json` | Writes one line of JSON for each pair of files. The width is 80 unless you give `--width`. See [JSON](#json) |
| `--version` | Shows the version and the commit it was built from |
| `-h`, `--help` | Shows the help |

Without `--width`, the code takes the width of the terminal, up to 128 columns a
side. You get two sides when each has 56 columns or more, which takes a terminal
about 127 wide. A new or deleted file is always one column. The width comes from
`COLUMNS`, or else from the terminal, or else is 80.

In the output, `-` is a line that went or changed, and `+` is a line that is new
or changed. Without colour, `^` under a line points at what changed in it. The
numbers are those of the lines in the files. One long line can become several
lines here, all with the same number, and several short ones can become one, with
the number of the first.

A block that moved has `<` at its old place and `>` at its new one, in a colour of
its own, and starts with a line such as `moved to line 210`. What changed in it on
the way is still red and green. The old end of a block that did not change shows
only its first three lines when it has more than five. A block is a statement, a
class member or a JSX element, or a few of them side by side, of about three lines
or more, and it must have only one possible other end.

A function or method keeps its place when the other side has one of the same name in
the same class, impl, module or function, and the two bodies still share some code.
So when you pull a helper out of a method and put it just above, the old method lines
up with the new one, and only the statements that went into the helper show as
moved. This holds for Python, Rust, JavaScript and TypeScript. When a scope holds two
of one name, or two such pairs swapped places, Šanû leaves them to the matcher and
the moves pass as before.

When only the layout differs, `sanu` prints `Formatting only`.

The exit code is 0 when it worked, with or without changes, and 2 when it did not.

## Git

To use Šanû for `git diff`, set `GIT_EXTERNAL_DIFF`:

```
GIT_EXTERNAL_DIFF=sanu git diff
GIT_EXTERNAL_DIFF='sanu --width 80' git diff
GIT_EXTERNAL_DIFF='sanu --json' git diff
```

The last writes one line of JSON for each file that changed. git gives Šanû the
paths, modes and renames, and the JSON reports them.

To make it the default for `git diff` in one repository (or everywhere, with
`--global`):

```
git config diff.external sanu
```

`git diff --no-ext-diff` then gives git's own diff.

As a difftool:

```
git config --global difftool.sanu.cmd 'sanu "$LOCAL" "$REMOTE"'
git difftool --tool=sanu --no-prompt
```

or once, with no config: `git difftool -y -x sanu`.

## JSON

`sanu --json OLD NEW` writes one line of JSON for the pair. For
`x = 1` changed to `x = 2` in a file `a.py`, laid out here over several lines:

```json
{
  "path": "a.py", "old_path": "a.py", "status": "changed",
  "old_mode": null, "new_mode": null, "width": 80,
  "language": "python", "not_shown": null, "formatting_only": false,
  "as_written": null,
  "matched_by": {"name": "difftastic", "reason": null},
  "rows": [
    {
      "old": {
        "text": "x = 1", "first_line": 1, "last_line": 1,
        "changed": true, "moved": null,
        "tokens": [
          {"start": 0, "end": 1, "kind": "name", "mark": "unchanged", "line": 1, "col": 0},
          {"start": 2, "end": 3, "kind": "punctuation", "mark": "unchanged", "line": 1, "col": 2},
          {"start": 4, "end": 5, "kind": "number", "mark": "removed", "line": 1, "col": 4}
        ]
      },
      "new": {
        "text": "x = 2", "first_line": 1, "last_line": 1,
        "changed": true, "moved": null,
        "tokens": [
          {"start": 0, "end": 1, "kind": "name", "mark": "unchanged", "line": 1, "col": 0},
          {"start": 2, "end": 3, "kind": "punctuation", "mark": "unchanged", "line": 1, "col": 2},
          {"start": 4, "end": 5, "kind": "number", "mark": "added", "line": 1, "col": 4}
        ]
      }
    }
  ]
}
```

| Field | What it holds |
|---|---|
| `path`, `old_path` | The new path and the old one. `old_path` is null for a new file, and `path` is the old path of a deleted one |
| `status` | `changed`, `added`, `deleted` or `renamed` |
| `old_mode`, `new_mode` | What git gave, such as `100644`, or null |
| `width` | The code columns of each side |
| `language` | The `name` of the file's language (see `sanu languages --json`), or null. `javascript` covers `.js`, `.mjs` and `.cjs` |
| `not_shown` | Why there are no rows, as for a binary file, or null |
| `formatting_only` | Whether only the layout differs, or nothing does |
| `as_written` | Null when both sides are formatted. If not, the `reason`, and the `side` (`old` or `new`) that it is about, or null |
| `matched_by` | The `name` of the matcher (`difftastic`, `plain_tokens` or `words`), and the `reason` when difftastic gave up and a plainer token diff took over. Null when there was nothing to match |
| `declarations` | When either side has functions or methods, `old` and `new` lists give each `name`, `first_line` and `last_line`. Lines refer to the original file, count from 1, and include decorators. Outer declarations come before nested ones |
| `rows` | Every row, also those with no change. Each has an `old` and a `new` cell, and one of them can be null |

A cell has:

| Field | What it holds |
|---|---|
| `text` | The line, without its line ending |
| `first_line`, `last_line` | The lines of the file it came from, counted from 1. Null for a blank line that the formatter added |
| `changed` | Whether the line holds a change. Moved code counts as one. A blank line can be changed and have no token to say so |
| `moved` | For a line of a block that moved, the `first_line` and `last_line` of that block on the other side, as lines of that file. Null for any other line |
| `indent_change` | Only in Python, on both cells of a row whose code moved into or out of blocks: the new depth minus the old, so `1` is one level deeper on either side. Absent otherwise. A row whose only change is depth has `changed` false and no token marks, and a file with only such rows is not `formatting_only` |
| `tokens` | For each token: its `start` and `end`, its `kind` (such as `name`, `keyword`, `string` or `comment`), its `mark` (`unchanged`, `added`, `removed` or `moved`), and the `line` and `col` where it starts in the file |

**`start` and `end` are UTF-16 units into `text`**, counted from 0, so
`text.slice(start, end)` in JavaScript is the token. `line` counts from 1 like
`first_line`, and `col` is UTF-16 units into that line of the file, counted from 0,
after a byte order mark is taken off and `\r\n` becomes `\n`. A token the formatter
added, such as a trailing comma, has no `line` or `col`. Where the formatter changed
a token's spelling (its quotes, say), they say where the token starts, and the
file's text there differs.

In a block that moved, a token that is the same at both ends has the mark `moved`,
and one that changed on the way has `added` or `removed`. Each of its cells has
`moved`, even a blank line and one where every token changed. A row never holds a
cell of each end: each stays where it is in its own file.

A program that reads this should accept marks, kinds and fields that it does not
know.

`sanu languages --json` prints the languages as one line of JSON, in order:

```json
[{"name":"python","extensions":[".py",".pyi"],"viewers":"on"}, ...]
```

`viewers` is `on` or `off`. It says whether the language is ready for programs
that show diffs to people. A new language starts as `off` until it has been tried
on real code. A program may still show an `off` language, as the command and the
demo do.

## sanu serve

`sanu serve` is for a program that keeps sanu running and sends it many files. It
reads one line of JSON for each request on stdin and writes one line of JSON for
each answer on stdout, in the same order, and flushes after each. A blank line gets
no answer. It stops, with exit code 0, at the end of stdin.

| Request field | What it holds |
|---|---|
| `id` | Anything. It comes back as it is |
| `path` | The file's path in the repository, which gives the language |
| `old_path` | The old path of a renamed file. Leave it out otherwise |
| `language` | A language `name`, to override the path, such as `html` for a template with no extension. Leave it out or null to go by the path. `javascript` with a `.mjs` or `.cjs` path keeps that extension's mode |
| `old`, `new` | The two texts. An empty `old` with a `new` is an added file, and the other way round a deleted one, as `/dev/null` is for the command |
| `old_present`, `new_present` | Optional booleans. Left out or `false`, an empty text next to a non-empty one means a missing file. `true` makes it a file that is there and empty, which for JSON is a syntax error |
| `widths` | A list of widths, each from 1 to 320 |

For example:

```
$ printf '%s\n' '{"id":1,"path":"a.py","old":"x = 1\n","new":"x = 2\n","widths":[40,80]}' | sanu serve
{"id":1,"widths":{"40":{...},"80":{...}}}
```

The answer is `{"id": ..., "widths": {"40": ..., "80": ...}}`, where each width
holds what `--json` writes for that pair at that width. Matching happens once for
each request, and only the layout is done again for each width. A request it
cannot read (not JSON, a field missing or of the wrong kind, a language it does not
know) gets `{"id": ..., "error": "..."}`, with a null `id` when it cannot find one.
If the formatter or the matcher crashes, every width shows the texts as written,
with that reason in `as_written`, and the next request goes on as usual.

The request `{"op":"languages"}` gets the same list as `sanu languages --json`:
the bare list, on one line, with no `id`.

A request with a text over 50,000 bytes goes to `sanu serve-one`, a second process
that answers that one request and ends, so that code nested too deep for the stack
ends only that process. Its request is then shown as written. Code that deep fits
in a smaller text only by chance, and there it ends `sanu serve`, which the caller
should start again.

With `SANU_FAULTS=1` set, tests can make a request go wrong with a line of the new
text: `# sanu-fault: panic` crashes the matcher, `# sanu-fault: overflow`
overflows the stack (and so ends `sanu serve` itself for a small text), and
`# sanu-fault: sleep 500` waits that many milliseconds before it answers. Without
the setting they are ordinary comments.

## The Rust library

There are two crates. Neither is on crates.io, so take them from git:

```toml
[dependencies]
sanu = { git = "https://github.com/almost/sanu" }
sanu-json = { git = "https://github.com/almost/sanu" }
```

- **`sanu`** (`crates/sanu`) takes two texts, a language and a width, and gives
  the rows. `sanu::diff::diff` is the simple way in. For several widths of the same
  pair, make a `sanu::diff::Pair` and call `at(width)` on it, so the matching
  happens once.
- **`sanu-json`** (`crates/json`) turns two texts into the JSON that
  `sanu --json` writes, with no files, git or terminal.

```rust
use sanu::diff::diff;
use sanu::language::Language;

fn main() {
    let old = "def total(items):\n    return sum(items)\n";
    let new = "def total(items, tax):\n    return sum(items) * tax\n";

    // Rows of old and new lines, laid out at 40 columns.
    let result = diff(old, new, Some(Language::Python), 40);
    for row in &result.rows {
        let old = row.old.as_ref().map_or("", |cell| &cell.text);
        let new = row.new.as_ref().map_or("", |cell| &cell.text);
        println!("{old:<30} | {new}");
    }

    // The JSON that `sanu --json --width 40` writes, as a serde_json::Value.
    let json = sanu_json::diff_texts(Some(old), Some(new), "total.py", "total.py", None, 40);
    println!("{}", json["matched_by"]["name"]);
}
```

`None` for the language in `diff` shows the texts as written. To `diff`, an empty
text is a file that is not there. A caller that knows better sets `present` in
`sanu::diff::Options` and passes the options to `Pair::new`: an empty file that is
there is then laid out like any other text, which for JSON is a syntax error.
`diff_texts` takes `None` for a side that is not there, and `Some("")` for an empty
file.

### How it works

1. Both sides are formatted at 320 columns, by Ruff, Biome or Šanû's own code. If
   the two are then the same, apart from blank lines, only the layout changed.
2. A matcher says which tokens are the same on both sides, functions and methods
   of one name in one scope keep to each other, and the moves pass looks for
   blocks that went elsewhere. This happens once, and its marks serve
   every width.
3. Both sides are formatted again at the reader's width, and take over the marks.
4. The old side takes the new side's line breaks where the two match.
5. Lines that hold the same tokens share a row.

| In `crates/sanu/src/` | Does |
|---|---|
| `language` | What differs by language: read, format, compare the syntax trees, and say which tokens a formatter may add or drop |
| `walk` | Steps through two layouts of the same code. Original line numbers and the marks at other widths come from it |
| `layout` | Formats a text, or leaves it as written and says why |
| `matcher` | Tokens in, matches out: difftastic, and the plain token diff that takes over past its limits |
| `declarations` | Pairs functions and methods by name and scope, and keeps their matches inside each pair |
| `moves`, `nesting`, `loose`, `jsx` | Moved blocks, lines that left a block by their indentation, commas and brackets of the layout, spaces in JSX |
| `relayout` | Copies the line breaks |
| `rows`, `marks` | Pairs the lines and cuts them into marked tokens |
| `diff` | Runs all of it in order. Start reading here |

**A formatter may change only a short list of things**, and the walk refuses the
rest: the file is then shown as written. Each plug-in's `optional` says which
tokens its formatter may add or drop, and `same_meaning` compares the syntax trees.

### Limits

`sanu::matcher` deals with the first three of these by itself. It gives up on
difftastic at a limit on the bytes, the steps or the depth, and compares the tokens
in a plainer way. The formatters still need a large stack for deep nesting. The
limits come from difftastic, and hold for `sanu::matching::compare`.

- **Time**: `graph_limit` counts steps in the search for the best match, for each
  changed section and not for the whole file. A file with many changed sections can
  take many times the limit. `total_limit` is for the whole file, and is off unless
  you set it.
- **Deep nesting** can overflow the stack, which ends the whole process. With a
  2 MB stack, 2000 nested lists were fine and 5000 were not. A server should run
  `compare` in a process it can lose, or on a thread with a large stack, or set
  `depth_limit`.
- **Very long strings** take memory that grows with the square of their lines. One
  unchanged Python string took 59 MB for 1000 lines, 1.3 GB for 5000 and 5.3 GB for
  10,000. Set a lower `byte_limit` if you cannot spare that, or use
  `match_whole_tokens`.
- **Carriage returns**: `difft` drops them before it compares, and the library does
  not. Drop them first if you want the same answer as `difft`.

## WebAssembly

`crates/wasm` builds Šanû for the browser with wasm-bindgen. It exports
`diff(old, new, pathOrLanguage, width)`, which returns the same JSON text as
`sanu --json --width WIDTH`, and `languages()`. `bin/wasm` builds it into
`target/wasm-pkg`. It lays out Rust with Šanû's own formatter, as the command
does.

```js
import init, { diff } from './sanu_wasm.js';

await init();
const result = JSON.parse(diff('x = 1\n', 'x = 2\n', 'python', 80));
```

[crates/wasm/README.md](crates/wasm/README.md) has the whole API, what the build
needs, what sets the size of the module, and what to do after a panic.

## Build and check

You need git, a C compiler, Python 3.11 or newer, and Rust through rustup. For the
WebAssembly build you also need a clang that targets wasm32 with its `llvm-ar`, and
`wasm-bindgen-cli` 0.2.130 (see [crates/wasm/README.md](crates/wasm/README.md)).
The browser checks need Node 20 or newer. Run everything from the top of the
repository.

These are the checks CI runs (`.github/workflows/ci.yml`), in order:

| Command | What it tells you |
|---|---|
| `cargo build --locked` | It builds |
| `cargo test --locked` | The library works, and agrees with the answers from `difft` (difftastic's program) saved in `samples/` |
| `cargo test --locked --all-features` | The same, with the languages that a default build leaves out |
| `cargo clippy --locked --workspace --exclude difftastic-matching --all-targets -- -D warnings` | Common mistakes in our Rust. It leaves out the vendored crate, whose upstream tests need crates we do not take |
| The same with `--all-features` | Common mistakes in the code of the other languages |
| `bin/vendor check` | `vendor/` is exactly upstream's files plus our patches, and the manifest lists every licence file in it. It fetches upstream |
| `bin/licences check` | Every licence is one we allow, the manifest matches the `Cargo.toml` files, and the notices are up to date. It also says what the licences mean for a release |
| `python3 -m unittest tests/test_licences.py tests/test_vendor.py` | The scripts work. Run `bin/licences check` first, as that installs the tools it needs |
| `cargo build --release --locked -p sanu-cli` | The release binary, which the next three use |
| `bin/wasm` | The WebAssembly module builds, into `target/wasm-pkg` |
| `bin/wasm-parity` | The module gives the same JSON as `sanu --json` on every sample and example of the languages it has, at widths 24 and 120 and Rust at 40 and 100 too, and a file of a language it leaves out is plain text |
| `bin/examples --check` | Each example on the demo site shows what its description claims, its `git diff` patch came from its files, and its layouts are what sanu gives now |

`node crates/wasm/test/smoke.mjs` is a quicker check of the module alone.

`bin/parity` checks that the library, built with `all-languages`, agrees with a
`difft` built from the same commit of difftastic, on our samples and upstream's,
and that the answers saved in `samples/` are up to date. CI does not run it, as it builds difftastic.

The first `bin/parity` for each commit builds `difft`, and the first `bin/licences`
installs `cargo-deny` and `cargo-about`. Each takes a few minutes. They go in
`.work/`, which git ignores, and which you can delete when no `bin/vendor` edit or
update is open.

[samples/README.md](samples/README.md) describes the samples. Write them by hand,
or take them from an open project and put its source (the repository and the
commit) and its licence in a file beside them.

## The demo site

`site/` is the demo: a front page, the examples beside `git diff`, and a page that
compares your own files. It is all static files. Only the page that compares your
files loads the WebAssembly module (about 2.9 MB compressed), in a worker, with a
bar that shows how far it has come. The front page and the examples draw layouts
made at build time, so they load in a few tens of kilobytes.

Each example in `site/examples/` is a real commit from another open source
project. `examples.json` gives its source, and the example's folder holds
`SOURCE.md` (where it comes from and what we cut) and `LICENSE.txt` (the
project's licence). The site ships both, and `bin/licences notices` lists each
example in `THIRD-PARTY-NOTICES.txt`. To add one, take a commit under a licence
that `deny.toml` allows, and cut only whole top-level definitions that the commit
did not change. Pick a change where a line diff is clearly harder to read than
Šanû: a small change inside a reformat, or code that moved and changed on the way.

`bin/examples` makes the git patches at build time, with settings it lists in its
help. It also has `target/release/sanu` lay out each example at every width from 10
to 128 columns a side, and keeps a file for each width where the rows change: about
60 for the longest example. A page takes the widest that fits its panes, which has
the same rows as one made for the room it has, and fetches another when the window
changes. `inputs.json` records the versions of git and sanu. None of this goes in
git.

`bin/site` builds it into one folder:

```
bin/site target/site
```

`bin/site --wasm-from target/wasm-pkg target/site` reuses a module that `bin/wasm`
built. To serve it as GitHub Pages does, under `/sanu/`:

```
node site/test/serve.mjs target/site
```

and open <http://127.0.0.1:4510/sanu/>. Any static server will do, as every link is
relative.

The browser test uses Playwright, and runs against `target/site`:

```
cd site/test
npm ci
npx playwright install chromium
npx playwright test
```

`.github/workflows/pages.yml` builds the site and publishes it to GitHub Pages on
each push to `main`. `.github/workflows/release.yml` builds the binaries for a tag
`v*` and makes a draft release.

## Imported code

| Where | Whose |
|---|---|
| `crates/`, `bin/`, `lib/`, `tests/`, `samples/`, `site/`, `imports/` | Ours. The patches in `imports/` quote lines of the code they change |
| `vendor/difftastic/` | Part of [difftastic](https://github.com/Wilfred/difftastic) by Wilfred Hughes, under the MIT licence. **We changed it**: the patches in `imports/difftastic/` are every change, and its `Cargo.toml` and `src/lib.rs` are ours |
| `licences/` | Licence texts of other projects, word for word |
| The crates in `Cargo.lock` | Other people's. Cargo fetches them |

**One file, [imports/manifest.toml](imports/manifest.toml), records everything we
bring in.** Copy a project into `vendor/` only if we must patch it or cannot get it
as a library. Take the rest as crates, each pinned to an exact version or commit.
The top of the manifest describes each field. Its `[[notice]]` entries name code
inside a crate that is under another licence than the crate's own, with the text
in `licences/` when the crate lacks it.

`bin/licences notices` writes [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)
from the manifest and the crates. It has the licences and copyright lines of all of
it, and must go with any copy of the program.

### Licences we allow

`deny.toml` lists them: permissive licences such as MIT, BSD and Apache-2.0,
MPL-2.0 (for option-ext, which Biome needs), and GPL-3.0, LGPL-3.0 and AGPL-3.0.
`bin/licences check` fails on anything else, on a crate with no licence or no
licence text, and on a set of licences that no release could meet together. If a
licence is missing, unknown, or forbids some use (commercial use, for example), do
without the code. To allow another, add it to the table in `lib/release.py` and to
`deny.toml`.

### Code in doubt

A `[[notice]]` can have `in_doubt`: the licence the code may really be under, when
there is reason to doubt what its crate says. The notices file then says
"The original is under ..." for that part, and `bin/licences check` says what a
release would need if the doubt were right.

One doubt is open. The crate imara-diff, which difftastic uses to compare lists,
says it is under Apache-2.0. But it also says that its Myers diff is mostly ported
from git and GNU diff, whose files are under LGPL-2.1-or-later and
GPL-3.0-or-later. The manifest records both as `in_doubt`, and the notices file
holds the texts of git's and GNU diff's licences for that code.

### Move a project to another commit

This is how difftastic went from 0.71.0 to 0.72.0.

1. **Start from a clean tree** and give a tag, a branch or a commit hash:

   ```
   bin/vendor update difftastic 0.72.0
   ```

   If every patch applies, go to step 3.

2. **Repair the patch that failed.** Here it was `0002-Keep-only-the-Python-...`,
   which turns off each parser we do not use. Upstream had dropped three of them. A
   failure changes nothing in `imports/` or `vendor/`. The script leaves a work
   repository and prints the steps:

   ```
   cd .work/edit/difftastic
   git apply --3way .git/rebase-apply/patch
   ```

   There were three conflicts in `src/parse/tree_sitter_parser.rs`, all like this
   one:

   ```
                 Fortran => {
   ```

   "Ours" is the new upstream code and "theirs" is our patch. The F# parser had
   gone, so only the last `#[cfg(any())]` had to stay, for Fortran. With that done
   in all three:

   ```
   git add --all
   git am --continue
   cd ../../..
   bin/vendor continue difftastic
   ```

   To give up, run `bin/vendor abort difftastic`.

3. **Read the report.** It shows which licence files changed, and what changed in
   the files that the manifest watches. Those are the ones our `Cargo.toml` and
   `src/lib.rs` follow:

   - `Cargo.toml` and `Cargo.lock`: use the same version of each crate as upstream,
     with `=`, except where the formatter crates need a newer one. Patch 0003 does
     that for `rustc-hash` and `smallvec`.
   - `main.rs`: `compare` and `match_syntax` in our `lib.rs` follow its
     `diff_file_content`.
   - `options.rs`: our `lib.rs` has the same default limits.

   For 0.72.0 the crates we use and the limits were the same, so only our `version`
   had to change. [Change the first patch](#change-or-add-a-patch) for that. If a
   crate moves, change its `[[crate]]` entry too. If a crate with a `[[notice]]`
   entry moves, even one that we only get through another, read its new sources
   before you change the entry.

4. **Update the lock file and compare with the new `difft`:**

   ```
   cargo update --workspace
   bin/parity
   ```

   `bin/parity` names any crate whose version differs from upstream's. It must say
   `0 differ` for both sets of samples. It may also say that saved answers are out
   of date, because `difft` itself now answers differently. Then run:

   ```
   bin/parity --save
   git diff samples
   ```

   Upstream's changelog should explain each change. In 0.72.0 two commas in
   `samples/typescript/trailing-commas` stopped being changes, as difftastic now
   ignores a trailing comma in an enum and in a tuple type.

5. **Write the notices**, which name the commit, then run all the checks above and
   commit:

   ```
   bin/licences notices
   ```

### Change or add a patch

Never edit `vendor/` by hand. Open a work repository, which has one commit for each
patch:

```
bin/vendor edit difftastic
cd .work/edit/difftastic
```

Change the files. To add a patch, commit. To make the change part of a patch that
is there already, use its hash from the list that `edit` printed:

```
git add --all
git commit --fixup HASH
git rebase -i --autosquash upstream
```

Then go back and save:

```
cd ../../..
bin/vendor continue difftastic
```

Give each patch one purpose. Its commit message says what it changes and, below the
first line, why. Add lines rather than change upstream's where you can, so that the
patch still applies after the next update.

### Add a project

1. Add a `[[vendored]]` entry to the manifest, with the full commit hash. Take only
   the paths we need, and always the licence files. Look for code inside under
   another licence, and watch the files that our patches will have to follow.
2. Run `bin/vendor rebuild NAME`, then make patches as above.
3. Add `vendor/NAME` to `members` in `Cargo.toml`, and a `[[crate]]` entry to the
   manifest for each crate it needs. Pin those with `=` in its own `Cargo.toml`,
   through a patch.
4. Run `cargo build`, `bin/licences notices` and the checks.

### Add a crate

1. Add it to our `Cargo.toml` with an exact version, such as `glob = "=0.3.4"`. For
   one from git, give `rev` the full commit, and add the repository to `allow-git`
   in `deny.toml`.
2. Add a `[[crate]]` entry to the manifest.
3. Run `cargo build`, `bin/licences notices` and `bin/licences check`. If they ask
   for a text or name a file that may be for other people's code, read the crate's
   sources and add a `[[notice]]` entry. Look for copied code in the sources anyway,
   as the tools only see what a crate declares.

## Adding a language

Every fact about a language lives in one `LANGUAGES` table in
`crates/sanu/src/language.rs`. The command, `sanu serve`, the JSON and the
WebAssembly build read it, so adding a language adds no list anywhere else.

1. **Add the files.** Write `crates/sanu/src/language/<name>.rs` (and a
   `language/<name>/` folder if it needs one). It holds the plug-in: read, format,
   compare the syntax trees and say which tokens a formatter may add or drop. Add a
   variant to the `Language` enum and a row to `LANGUAGES` with its `name`,
   `extensions`, `plugin` and `matcher` (`Grammar`, `Tokens` or `Words`). Set
   `viewers: Off`. A language matched with `Tokens` reports `plain_tokens` in the
   JSON, with no `reason`.
2. **Test it.** Add `samples/<name>/` pairs for a layout change, a token change, a
   syntax error and a formatting-only change. Add tests for the reader and for
   `same_meaning`, a CLI test of the `--json` output, and a serve test that uses
   the `language` override.
3. **Try it on real code**, at the widths you expect people to use. Set
   `viewers: On` to open with Šanû's layout, or `viewers: AsWritten` to offer
   the layout and open the file as written.

## Licence

Šanû is under the MIT licence: see [LICENSE](LICENSE). It includes code from other
projects under their own licences, which
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) lists in full. Any copy of the
program must carry both files.
