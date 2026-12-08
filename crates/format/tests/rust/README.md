# Rust test set

- `reference/`: rustfmt's own formatting fixtures, a link to
  `vendor/rustfmt-tests/src/tools/rustfmt/tests` (MIT OR Apache-2.0, rust-lang/rust
  tag 1.100.1, the same source as the pinned toolchain's rustfmt).
  `imports/manifest.toml` records the commit,
  both licences and every file taken; `bin/vendor` keeps the copy exact.
- `edge/`: our own small cases, one `NAME.rs` input each, for every case the spec
  lists (signatures and `where`, fn-pointer types, method chains, chains with
  closures, `write!` and `assert_eq!` with `format!`, `vec!`, boolean conditions,
  match arms, struct literals, use lists, long strings, comments, attributes, deep
  indent). `NAME.expected.100.rs` is what the pinned rustfmt gives at width 100 with
  the options `crates/sanu/src/language/rust.rs` uses (edition 2024, an empty config,
  `reorder_imports=false`, `reorder_modules=false`, `merge_derives=false`,
  `force_explicit_abi=false`). `NAME.expected.24.rs` and `NAME.expected.40.rs` are our
  own output, read by eye; `bin/format-compare rust --set edge --write-expected`
  writes all three from our output, so read the change before committing it.
- `real.toml`: files from public repositories, as commit and path. See below.

## rustfmt's fixture format

`tests/source/X.rs` is an input and `tests/target/X.rs` is what rustfmt gives for
it. A file in `target/` with no twin in `source/` is already formatted, so it is
its own expected output. A line `// rustfmt-OPTION: VALUE` at the top of a file
sets a rustfmt option for that file.

Only default-config files are kept: a file is dropped when it, or its twin, has a
`// rustfmt-` line, or when it sits under `configs/` (one folder per option). The
set holds 320 source/target pairs and 151 target-only files (791 files).
Dropped: 477 pairs (of 797 in rustfmt; 152 source files sit under `configs/`) and
the one source file with no target (`hello2.rs`). The fixtures are not Rust modules
that compile together; read each as a file alone. Some are not valid Rust, and
rustfmt gives them back as they are, so our formatter should refuse them.

`cargo test -p sanu-format --test rust_reference` checks that each edge case gives
its expected files, that a second pass changes nothing at 24, 40, 100 and 320 on
every edge and reference file, and that no line runs over at 24 or 40 unless a
string, name or comment makes it. With `-- --nocapture` it also prints how many
fixtures and edge cases match rustfmt at 100. The bar against rustfmt is in
`bin/format-compare rust`, with the causes of difference in
`crates/format/differences/rust.md`.

## real.toml

- ripgrep 16.0.0 (669cb4c7): 20 files under `crates/`, not tests or build scripts.
- difftastic 0.72.0 (6201bc98): 16 files under `src/`.

Nothing is copied; the harness reads each file with `git show` from a clone of the
repository, found in `$SANU_TRIAL_REPOS` under the URL without its scheme and with
`/` as `__` (for example `github.com__BurntSushi__ripgrep`). Make each as
`trial/CSHARP.md` makes the dotnet/runtime clone, with the commit above:

    git clone --filter=blob:none --no-checkout -o upstream https://github.com/BurntSushi/ripgrep \
      "$SANU_TRIAL_REPOS/github.com__BurntSushi__ripgrep"
