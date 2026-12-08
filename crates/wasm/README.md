# sanu-wasm

Šanû for the browser. It exports two functions through wasm-bindgen:

- `diff(old, new, pathOrLanguage, width)`: the JSON text that
  `sanu --json --width WIDTH` writes for the same two texts. `null` (or
  `undefined`) for a side means the file is not there, as /dev/null does for the
  command, and the JSON names it /dev/null. An empty string is an empty file.
  `pathOrLanguage` is a language name from `languages()`, which gives a path such
  as `example.py` in the JSON, or a path, whose extension picks the language as the
  command does. It throws an `Error` when both sides are `null` or the width is not
  from 1 to 320. A name gives `example.` and the language's first extension:

  | name | path | name | path |
  |---|---|---|---|
  | `rust` | `example.rs` | `javascript` | `example.js` |
  | `python` | `example.py` | `jsx` | `example.jsx` |
  | `typescript` | `example.ts` | `toml` | `example.toml` |
  | `tsx` | `example.tsx` | `css` | `example.css` |
  | `html` | `example.html` | `json` | `example.json` |

  Those are the ten of a default build, which the demo uses. Build with a Cargo
  feature such as `lang-go`, or `all-languages`, to add Markdown (`example.md`),
  Go, PHP, Ruby, C, C++, Java, C#, Swift or Kotlin. Without it, their files are
  plain text, as an unknown extension is.

  `javascript` reads the text as a `.js` file, a module that may hold JSX. Give a
  path ending in `.mjs` or `.cjs` for a plain module or a script.

  Rust, and C# when it is on, run Šanû's own formatter (`crates/format`) in the
  module, as the command does. Every language gives exactly the command's JSON,
  and `bin/wasm-parity` checks it against a command built with the same features,
  at widths 24 and 120, Rust at 40 and 100 too, and C# at 40 and 80.
- `languages()`: the JSON text of `sanu languages --json`.

## Building

`bin/wasm` builds it into `target/wasm-pkg` (or `--out DIR`), with LICENSE and
THIRD-PARTY-NOTICES.txt beside the module. It uses the default features, so the
module has the ten core languages. It needs:

- a clang that targets wasm32, and llvm-ar. On a Mac, Apple's clang cannot, so
  `brew install llvm`. On Linux, the distribution's clang and llvm will do. Set
  `SANU_WASM_CLANG` and `SANU_WASM_AR` if they are not where the script looks.
- wasm-bindgen-cli at the version Cargo.toml pins (0.2.130):
  `cargo install wasm-bindgen-cli --version 0.2.130`. `SANU_WASM_BINDGEN` names it.
- the wasm32-unknown-unknown target: `rustup target add wasm32-unknown-unknown`.

The grammars are C. The script points clang at the libc headers that
tree-sitter-language 0.1.7 ships for wasm, and at `c-include/`, our copy of its
assert.h, which every grammar would otherwise define a second time. c-include/
also has wchar.h, and wctype.h and string.h on top of tree-sitter-language's, for
what the Ruby, C++, Kotlin and PHP scanners call and its headers lack. src/lib.rs
defines memchr, strchr, strcmp, iswlower, iswupper, iswxdigit, towlower and
towupper (Unicode through Rust's `char`), and malloc, calloc, realloc, free and
abort for that C, from Rust's allocator,
because the ones tree-sitter-language ships write from address 0 up, over Rust's
stack.

`node crates/wasm/test/smoke.mjs` checks the build. With `SANU` set to a sanu
command, it also checks that every sample gives the command's JSON.

## Size

`bin/wasm` reports the module's size. On 8 December 2026, with the default
features (the ten core languages), it was 13,466,838 bytes, 2,920,631 gzipped.
With all ten other languages it was 38,302,179 bytes, 4,859,992 gzipped, on 7
December 2026. Moving Rust from rustfmt (now removed from Šanû) to Šanû's own
formatter added 58,940 bytes (22,770 gzipped) to it, and the page no longer
fetches `rustfmt.wasm` (6,310,754 bytes, 1,663,394 gzipped).

The main module is the larger part. Much of it is the grammars' parse tables. Go, PHP, Ruby, C,
C++, Java, C#, Swift and Kotlin added 23,097,499 bytes (about 1,744,000 gzipped)
to the 13,195,840 (about 2,834,000 gzipped) before them: their Tree-sitter
grammars, whose parse tables are large, and Šanû's own code for them. Rust and
Markdown added about 425,000 bytes (153,000 gzipped) to the 12,771,274 (2,681,000 gzipped)
before them: rust-analyzer's parser, pulldown-cmark and Šanû's own code for the
two. Before CSS, HTML, JSON and TOML came, the module was 11,275,103 bytes
(2,381,000 gzipped); Biome's CSS parser and formatter, and Šanû's own code for
those four, make the difference.

`bin/wasm` builds with `--cfg no_salsa_async_drops`. Without it, rust-analyzer's
parser drops each tree on a thread of its own, and wasm32 cannot start a thread,
so every Rust file would panic.

What sets the size:

The figures below are from an earlier module of about 12,800,000 bytes.

- `[profile.wasm]` in the root Cargo.toml, which only bin/wasm uses, so the
  command's release build is as it was: `opt-level = "z"`, `lto = true`,
  `codegen-units = 1`, `panic = "abort"` (which wasm32-unknown-unknown has anyway).
  `opt-level = "s"` gave 2,546,337 gzipped and `3` gave 2,935,795.
- wasm-bindgen drops the name and producers sections.
- No wasm-opt. `-Oz` makes the raw module smaller (8,869,643 bytes) but the
  gzipped one larger (2,650,214, and 1,912,941 with brotli), as it splits the data
  into many segments and rewrites code in a way that compresses less well. `-O3`
  was no better (2,652,661 gzipped). A browser fetches the compressed module, so we
  leave it out. To try it, set `SANU_WASM_OPT_FLAGS`, such as `-Oz`, and
  `SANU_WASM_OPT` if wasm-opt is not on PATH.

## Panics and traps

The command catches a panic in the formatter or the matcher and shows the files as
written instead. wasm32-unknown-unknown cannot unwind, so here a panic aborts:
the call throws a `WebAssembly.RuntimeError`, after the panic message goes to
`console.error`. The instance is then broken, as its stack and heap may be half
way through a change, so **a caller must make a fresh instance after any
`RuntimeError`** and not call the old one again. An `Error` from a bad argument
leaves the instance as it was. None of our samples panics.
