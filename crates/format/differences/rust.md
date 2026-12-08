# Rust differences at width 100

Each entry is one cause of difference from rustfmt 1.100.1 at width 100, run with the options `crates/sanu/src/language/rust.rs` uses (edition 2024, no import, module or derive reordering, no derive merging, no explicit ABI). It gives a short example of rustfmt's output and ours, why ours stays, and the files it covers.

`bin/format-compare rust` reads the file lists: a line ``- SET `NAME` `` under an entry's `###` heading, where SET is `real`, `reference` or `edge` and NAME is the file's name in the report. A file counts as recorded when an entry names it, and an entry may name a file that differs for other causes too, as long as each of its causes has an entry. With `--strict` (the default) the command fails when a real or edge file differs at 100 and no entry names it, when fewer than 95% of real files are identical or recorded, and when an entry names a file that is now identical (a stale entry).

Entries under "Known gaps" count as recorded too: they explain a difference but do not defend it. The report counts apart the files a known gap covers.

## Kept on purpose

Ours stays by design: rustfmt's edit would make Šanû's check refuse the file (so Šanû would show it as written), the spec puts the case out of scope, or rustfmt gives up where the formatter does not.

### No comma added or dropped inside a macro call

rustfmt:

```rust
vec![
    concat(vec![
        line(),
        child(body),
    ]),
]
```

Šanû:

```rust
vec![
    concat(vec![
        line(),
        child(body)
    ]),
]
```

When a list inside a macro call breaks, rustfmt adds a comma after its last
item, and when one joins, it drops it. The spec says the formatter adds no
comma or brace inside a macro, because Šanû's check reads a macro's contents
as tokens and refuses the edit (it allows one only at the end of a `vec![...]`
that sits in no other macro). rustfmt's edit would make the whole file show as written.

Files:

- real `067d693a/sanu/crates/format/src/csharp/declarations.rs`
- real `067d693a^/sanu/crates/format/src/csharp/declarations.rs`
- real `0cea0dba/sanu/crates/format/src/csharp/declarations.rs`
- real `0cea0dba^/sanu/crates/format/src/csharp/declarations.rs`
- real `7a9e579d/sanu/crates/format/src/csharp/declarations.rs`
- real `7a9e579d/sanu/crates/format/src/csharp/statements.rs`
- real `7a9e579d^/sanu/crates/format/src/csharp/declarations.rs`
- real `7a9e579d^/sanu/crates/format/src/csharp/statements.rs`
- real `7d95d6ab/sanu/crates/format/src/csharp/declarations.rs`
- real `7d95d6ab/sanu/crates/format/src/csharp/expressions.rs`
- real `7d95d6ab^/sanu/crates/format/src/csharp/declarations.rs`
- real `7d95d6ab^/sanu/crates/format/src/csharp/expressions.rs`
- real `988b7259/sanu/crates/format/src/csharp/expressions.rs`
- real `988b7259/sanu/crates/format/src/csharp/statements.rs`
- real `988b7259^/sanu/crates/format/src/csharp/statements.rs`
- real `99763818/sanu/crates/format/src/csharp/declarations.rs`
- real `99763818/sanu/crates/format/src/csharp/statements.rs`
- real `99763818^/sanu/crates/format/src/csharp/declarations.rs`
- real `d2e0d361/sanu/crates/format/src/csharp/declarations.rs`
- real `d2e0d361/sanu/crates/format/src/csharp/statements.rs`
- real `d2e0d361^/sanu/crates/format/src/csharp/declarations.rs`
- real `d2e0d361^/sanu/crates/format/src/csharp/statements.rs`
- real `db340178/sanu/crates/format/src/csharp/declarations.rs`
- real `db340178/sanu/crates/format/src/csharp/expressions.rs`
- real `db340178/sanu/crates/format/src/csharp/statements.rs`
- real `f0955ec3/sanu/crates/format/src/csharp/declarations.rs`
- real `f0955ec3/sanu/crates/format/src/csharp/statements.rs`
- real `f0955ec3^/sanu/crates/format/src/csharp/declarations.rs`
- real `f0955ec3^/sanu/crates/format/src/csharp/statements.rs`
- real `f57a52bf/sanu/crates/format/src/csharp/declarations.rs`
- real `f57a52bf^/sanu/crates/format/src/csharp/declarations.rs`
- real `f95318e9/sanu/crates/format/src/csharp/declarations.rs`
- real `f98fa78c/sanu/crates/format/src/csharp/declarations.rs`
- real `f98fa78c/sanu/crates/format/src/csharp/statements.rs`
- real `f98fa78c^/sanu/crates/format/src/csharp/declarations.rs`
- real `f98fa78c^/sanu/crates/format/src/csharp/statements.rs`
- real `fbf50913/sanu/crates/format/src/csharp/declarations.rs`
- real `fbf50913^/sanu/crates/format/src/csharp/declarations.rs`
- real `fc58dd74/sanu/crates/format/src/csharp/declarations.rs`
- real `fc58dd74^/sanu/crates/format/src/csharp/declarations.rs`

### No braces added round a closure body inside a macro call

rustfmt:

```rust
vec![
    token_of(node, ")").map_or(Doc::Null, |close| {
        concat(vec![leaf(close), trailing(close)])
    }),
]
```

Šanû:

```rust
vec![
    token_of(node, ")").map_or(
        Doc::Null,
        |close| concat(vec![leaf(close), trailing(close)])
    ),
]
```

Outside a macro the formatter adds the braces as rustfmt does. Inside one
the check reads tokens and refuses them, as for the comma above, so the
arguments break instead. Where even that leaves the closure too long, the
line runs over 100 (the `.map(|part| ...)` line in four of these files).
This is the price of the spec's rule, not a better layout.

Files:

- real `7a9e579d/sanu/crates/format/src/csharp/statements.rs`
- real `7a9e579d^/sanu/crates/format/src/csharp/statements.rs`
- real `988b7259/sanu/crates/format/src/csharp/statements.rs`
- real `988b7259^/sanu/crates/format/src/csharp/statements.rs`
- real `99763818/sanu/crates/format/src/csharp/statements.rs`
- real `d2e0d361/sanu/crates/format/src/csharp/statements.rs`
- real `d2e0d361^/sanu/crates/format/src/csharp/statements.rs`
- real `db340178/sanu/crates/format/src/csharp/statements.rs`
- real `f0955ec3/sanu/crates/format/src/csharp/statements.rs`
- real `f0955ec3^/sanu/crates/format/src/csharp/statements.rs`
- real `f98fa78c/sanu/crates/format/src/csharp/statements.rs`
- real `f98fa78c^/sanu/crates/format/src/csharp/statements.rs`

### `extern "C"` kept

rustfmt:

```rust
pub unsafe extern fn malloc(size: usize) -> *mut c_void {
```

Šanû:

```rust
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
```

Šanû runs rustfmt with `force_explicit_abi=false`, which drops the `"C"`.
That changes a string token, which Šanû's check refuses, so the formatter
keeps the ABI as written. A signature that then no longer fits breaks its
parameters.

Files:

- real `6201bc98/src/parse/tree_sitter_parser.rs`
- real `748857ea/sanu/crates/wasm/src/lib.rs`
- real `748857ea/sanu/trial/rustfmt/src/lib.rs`
- real `748857ea^/sanu/crates/wasm/src/lib.rs`
- real `748857ea^/sanu/trial/rustfmt/src/lib.rs`
- real `8e1083b6/sanu/crates/wasm/src/lib.rs`
- real `8e1083b6^/sanu/crates/wasm/src/lib.rs`
- real `96221c1d/sanu/trial/rustfmt/src/lib.rs`
- real `c9ba1886/sanu/crates/rustfmt-wasm/src/lib.rs`
- real `c9ba1886/sanu/crates/wasm/src/lib.rs`
- real `c9ba1886^/sanu/crates/wasm/src/lib.rs`
- reference `cfg_if/detect/os/freebsd/auxvec.rs`
- reference `issue-2164.rs`
- reference `issue-4120.rs`
- reference `issue-6561/variadic.rs`
- reference `issue-945.rs`
- reference `issue_4528.rs`
- reference `issue_4963.rs`
- reference `target-only/fn.rs`
- reference `target-only/issue-4068.rs`
- reference `target-only/issue-4159.rs`
- reference `target-only/issue-4313.rs`
- reference `target-only/raw_identifiers.rs`
- reference `target-only/unsafe_extern_blocks.rs`

### `macro_rules!` and macro bodies that are not expressions stay as written

rustfmt:

```rust
macro_rules! c {
    ($name_or_number:expr, $pos:expr) => {
        CaptureRef {
            cap: $name_or_number.into(),
            end: $pos,
        }
    };
}
```

Šanû:

```rust
macro_rules! c {
    ($name_or_number:expr, $pos:expr) => {
        CaptureRef { cap: $name_or_number.into(), end: $pos }
    };
}
```

rustfmt formats a `macro_rules!` arm body as code, and some macro calls
whose contents are items, statements or blocks. The spec puts these out of
scope: such a body keeps its tokens, their order and their line breaks,
re-indented as a block. A macro call that holds a comment or a `[x; n]`
list also keeps its tokens as written. rustfmt's `;` after a `macro_rules!`
arm and its change of `vec!{}` to `vec![]` would change tokens the check
reads, so they stay out too.

Files:

- real `669cb4c7/crates/matcher/src/interpolate.rs`
- real `669cb4c7/crates/printer/src/macros.rs`
- reference `cfg_if/detect/arch/aarch64.rs`
- reference `cfg_if/detect/arch/arm.rs`
- reference `cfg_if/detect/arch/mips.rs`
- reference `cfg_if/detect/arch/mips64.rs`
- reference `cfg_if/detect/arch/powerpc.rs`
- reference `cfg_if/detect/arch/powerpc64.rs`
- reference `cfg_if/detect/arch/x86.rs`
- reference `gca.rs`
- reference `issue-1158.rs`
- reference `issue-1468.rs`
- reference `issue-1693.rs`
- reference `issue-2445.rs`
- reference `issue-2641.rs`
- reference `issue-2973.rs`
- reference `issue-3675.rs`
- reference `issue-4603.rs`
- reference `issue-4615/minimum_example.rs`
- reference `issue-6985.rs`
- reference `issue-7056.rs`
- reference `issue_4675.rs`
- reference `issue_4823.rs`
- reference `issue_5730.rs`
- reference `issue_5735.rs`
- reference `issue_5882.rs`
- reference `issue_7036.rs`
- reference `lazy_staic_before_2027.rs`
- reference `macro_not_expr.rs`
- reference `macros/rewrite-const-item.rs`

### Use order kept

rustfmt (fixture target):

```rust
use crate::detect::{bit, cache, Feature};
```

Šanû:

```rust
use crate::detect::{Feature, cache, bit};
```

Šanû runs rustfmt with `reorder_imports=false`, and its check refuses a
reorder. The harness compares a fixture with a live run when the two differ
only by reordering; these files differ in more, so they keep the fixture.

Files:

- reference `cfg_if/detect/os/linux/aarch64.rs`
- reference `cfg_if/detect/os/linux/auxvec.rs`
- reference `issue-2896.rs`

### Stray `;` kept

rustfmt:

```rust
let x = 5;
```

Šanû:

```rust
let x = 5;;
```

rustfmt drops empty statements. Šanû's check allows a `;` to come or go
only after a final `return`, `break` or `continue`, so the formatter keeps
the others.

Files:

- reference `assignment.rs`
- reference `issue-3672.rs`
- reference `issue-4018.rs`
- reference `issue_3245.rs`
- reference `issue_3561.rs`
- reference `issue_3868.rs`

### No comma added after the last `where` predicate

rustfmt:

```rust
where
    T: Copy,
{
```

Šanû:

```rust
where
    T: Copy
{
```

Šanû's check allows a trailing comma only before a closing bracket, and a
`where` clause has none, so the formatter keeps the clause's last comma as
written.

Files:

- reference `existential_type.rs`
- reference `fn-custom-2.rs`
- reference `fn-custom-3.rs`
- reference `fn-custom-4.rs`
- reference `issue-3194.rs`
- reference `issue-3253/paths/foo_bar.rs`
- reference `issue-4244.rs`
- reference `issue_4257.rs`
- reference `issue_4911.rs`
- reference `issue_4943.rs`
- reference `issue_5721.rs`
- reference `item-brace-style-same-line-where.rs`
- reference `where-clause-rfc.rs`

### Parentheses and empty lists as written

rustfmt:

```rust
let x = (1);
(|| 1..).field;
impl Foo for Bar {}
pub(in global::path) enum E {}
```

Šanû:

```rust
let x = (((1)));
|| 1.. .field;
impl<> Foo<> for Bar<>
where
{
}
pub(in ::global::path) enum E {}
```

rustfmt adds parentheses where a closure or float meets a `.`, drops doubled
ones, empty `<>` and empty `where` clauses, and a leading `::` in
`pub(in ...)`. The check refuses all but dropping doubled parentheses, and
the plan keeps parentheses as written, so that one is a choice: rustfmt's
output reads better there.

Files:

- reference `issue-3639.rs`
- reference `issue-4808.rs`
- reference `issue-5791.rs`
- reference `issue-7011.rs`
- reference `paren.rs`
- reference `pub-restricted.rs`

### Spaces at the end of a comment kept

rustfmt:

```rust
// hello world
```

Šanû:

```rust
// hello world␠␠
```

rustfmt trims the spaces after a comment's text. Šanû's check compares a
comment's text, spaces and all, so the formatter keeps them.

Files:

- reference `control-brace-style-always-same-line.rs`
- reference `issue-2896.rs`
- reference `issue-4243.rs`
- reference `issue-4245.rs`
- reference `issue-4427.rs`
- reference `markdown-comment.rs`

### Settings from another file of the crate

rustfmt (`issue-3434/no_entry.rs`, with `#![rustfmt::skip::macros(skip_macro_mod)]` in `lib.rs`):

```rust
    skip_macro_mod!(
This should be skipped.
        );
```

Šanû:

```rust
    skip_macro_mod!(
    This should be skipped.
        );
```

rustfmt reads a crate's module tree, so a skip in `lib.rs` reaches the files
under it. Šanû formats one file alone and cannot know of it.

Files:

- reference `issue-3434/no_entry.rs`
- reference `issue-3434/not_skip_macro.rs`

### rustfmt gives up on a long chain

rustfmt (left as written):

```rust
            Arg::new("dump-ts")
                .long("dump-ts")
                                .value_name("PATH")
```

Šanû:

```rust
            Arg::new("dump-ts")
                .long("dump-ts")
                .value_name("PATH")
```

A string too long for the width deep inside a chain makes rustfmt leave the
whole statement as written. The formatter lays out what it can and lets only
the string's line run over. Here ours reads better.

Files:

- real `6201bc98/src/options.rs`

## Fixtures made with other options

rustfmt itself, run as Šanû runs it, gives our output.

### Fixture targets made with other options

rustfmt (fixture target):

```rust
impl<
        Target: FromEvent<A> + FromEvent<B>,
    > Widget2 for WidgetEventLifter<Target, A, B>
```

Šanû, and rustfmt run with Šanû's options:

```rust
impl<
    Target: FromEvent<A> + FromEvent<B>,
> Widget2 for WidgetEventLifter<Target, A, B>
```

For these fixtures our output is byte for byte what the pinned rustfmt gives
with Šanû's options. The targets come from other options or an older
rustfmt: another style edition, import sorting, or a skip set in another
file.

Files:

- reference `cfg_if/detect/os/aarch64.rs`
- reference `cfg_if/detect/os/freebsd/aarch64.rs`
- reference `cfg_if/detect/os/freebsd/arm.rs`
- reference `cfg_if/detect/os/freebsd/powerpc.rs`
- reference `cfg_if/detect/os/linux/arm.rs`
- reference `cfg_if/detect/os/linux/mips.rs`
- reference `cfg_if/detect/os/linux/powerpc.rs`
- reference `cfg_if/detect/os/x86.rs`
- reference `issue-2111.rs`
- reference `issue-3253/paths/excluded.rs`
- reference `issue-3665/sub_mod.rs`
- reference `issue-3840/version-one_soft-tabs.rs`
- reference `target-only/issue-2329.rs`

## Known gaps

rustfmt's layout here is the one to copy, and the formatter does not yet.

### A chain as a `for` loop's value

rustfmt:

```rust
for (row, expected) in
    rows[..3]
        .iter()
        .zip(["// first copy", "// second copy", "// last"])
{
```

Šanû:

```rust
for (row, expected) in rows[..3]
    .iter()
    .zip(["// first copy", "// second copy", "// last"])
{
```

rustfmt moves the chain below `in` when it does not fit after it. We have
not found its rule yet.

Files:

- real `2d76b32a/sanu/crates/sanu/tests/csharp.rs`

### A comment between the operands of a binary expression

rustfmt:

```rust
let is_one_file = paths.len() == 1
    // Note that ...
    && !paths[0].is_dir();
```

Šanû:

```rust
let is_one_file = paths.len()
    == 1
    // Note that ...
    && !paths[0].is_dir();
```

A comment inside the expression makes the formatter break at every
operator, where rustfmt keeps the first comparison whole.

Files:

- real `669cb4c7/crates/core/flags/hiargs.rs`
- reference `target-only/comment-inside-const.rs`
- reference `target-only/comment-not-disappear.rs`

### A match arm's braces kept round a long chain

rustfmt:

```rust
InputSource::LineTerminated(_) => {
    std::io::BufReader::new(read).for_byte_line(|line| {
        ...
    })?
}
```

Šanû:

```rust
InputSource::LineTerminated(_) => std::io::BufReader::new(read)
    .for_byte_line(|line| {
        ...
    })?,
```

rustfmt keeps the block round an arm body that is a chain ending in a
closure over several lines; the formatter drops the braces and breaks the
chain.

Files:

- real `669cb4c7/crates/core/flags/hiargs.rs`

### `else` of a `let`-`else` after `})?`

rustfmt:

```rust
    })?
    else {
```

Šanû:

```rust
    })? else {
```

rustfmt puts `else` on its own line when the value spans lines and ends in
`?`; the formatter keeps it after the `?`.

Files:

- real `669cb4c7/crates/core/search.rs`

### Width guessed wrong inside a closure inside a chain

rustfmt:

```rust
let without_dot_slash =
    strip_if_is_prefix("./", ig.inner.dir.as_path());
```

Šanû:

```rust
let without_dot_slash = strip_if_is_prefix(
    "./",
    ig.inner.dir.as_path(),
);
```

The formatter guesses a value's indent from the block depth, which is wrong
inside a closure that is a chain's argument, so it thinks the value cannot
fit below the `=`.

Files:

- real `669cb4c7/crates/ignore/src/dir.rs`

### A binary expression whose right side is a chain

rustfmt:

```rust
1 + text.as_bytes()[..offset]
    .iter()
    .count()
```

Šanû:

```rust
1
    + text.as_bytes()[..offset]
        .iter()
        .count()
```

rustfmt lets a chain on the right of a short left side break in place.

Files:

- real `db340178/sanu/crates/sanu/src/language/markdown.rs`

### An `if let` value below the `=`

rustfmt:

```rust
if let (Some(i), Some(j)) =
    (gap_at(&a, l..left.start), gap_at(&b, r..right.start))
{
```

Šanû:

```rust
if let (Some(i), Some(j)) = (gap_at(&a, l..left.start), gap_at(&b, r..right.start))
{
```

rustfmt moves the value of a `let` condition below the `=` when the
condition does not fit on one line with its `{`; the formatter keeps it
after the `=` and puts the `{` below. The same rule gives the long
or-patterns in `if_while_or_patterns.rs`.

Files:

- real `db340178/sanu/crates/sanu/src/language/markdown.rs`
- reference `if_while_or_patterns.rs`

### Wide characters in a macro call

rustfmt:

```rust
assert_eq!(
    layout("界面 three four\n", 9).unwrap(),
    "界面\nthree\nfour\n"
);
```

Šanû:

```rust
assert_eq!(layout("界面 three four\n", 9).unwrap(), "界面\nthree\nfour\n");
```

The arguments are 58 characters, 62 display columns and 66 bytes. rustfmt
puts a call's arguments on one line only up to 60 columns, and breaks this
one; the formatter counts characters there, so it keeps the line.

Files:

- real `db340178/sanu/crates/sanu/src/language/markdown.rs`

### A chain after an array that breaks

rustfmt:

```rust
]
.into_iter()
.collect(),
```

Šanû:

```rust
]
    .into_iter()
    .collect(),
```

rustfmt keeps a chain's links at the indent of an array root that ends on
its own line.

Files:

- real `6201bc98/src/parse/tree_sitter_parser.rs`

### Generic arguments that hold a tuple

rustfmt:

```rust
) -> DftHashMap<
    usize,
    (
        tree_sitter::Tree,
        &'static TreeSitterConfig,
        HighlightedNodeIds,
    ),
> {
```

Šanû:

```rust
) -> DftHashMap<usize, (tree_sitter::Tree, &'static TreeSitterConfig, HighlightedNodeIds)> {
```

The line fits in 100, but rustfmt breaks it. We have not found the rule
that makes it.

Files:

- real `6201bc98/src/parse/tree_sitter_parser.rs`

### Comments in places rustfmt's fixtures test and real code seldom uses

rustfmt:

```rust
if false
// lone if comment
{
```

Šanû:

```rust
if false // lone if comment
{
```

Comments before a `{`, `where` or `=`, inside types, bounds, patterns and
chains, between an attribute and what it marks, in an empty block, and block
comments that sit beside a list item. The formatter keeps each comment, but
places it by simpler rules than rustfmt's, and several of these fixtures
check that rustfmt does not lose or move a comment. None shows up in the
real set.

Files:

- reference `chains_with_comment.rs`
- reference `control-brace-style-always-same-line.rs`
- reference `else-if-brace-style-always-same-line.rs`
- reference `expr-block.rs`
- reference `fn-param-attributes.rs`
- reference `issue-2256.rs`
- reference `issue-3194.rs`
- reference `issue-3532.rs`
- reference `issue-3984.rs`
- reference `issue-4120.rs`
- reference `issue-4243.rs`
- reference `issue-4244.rs`
- reference `issue-4245.rs`
- reference `issue-4427.rs`
- reference `issue-4646.rs`
- reference `issue_3853.rs`
- reference `issue_4475.rs`
- reference `issue_5686.rs`
- reference `mut_ref.rs`
- reference `struct_field_doc_comment.rs`
- reference `target-only/issue-1096.rs`
- reference `target-only/issue-1113.rs`
- reference `target-only/issue-3124.rs`
- reference `target-only/issue-5871.rs`
- reference `target-only/unindent_if_else_cond_comment.rs`
- reference `tuple.rs`
- reference `type-alias-where-clauses-with-comments.rs`

### A comment after the last item of a list

rustfmt:

```rust
let _ = std::ops::Add::add(
    10, 20, // ...
);
```

Šanû:

```rust
let _ = std::ops::Add::add(
    10,
    20
    // ...
);
```

rustfmt adds a comma before a comment that ends a list. Šanû's check
refuses a comma that comes in beside a comment, so the formatter leaves it
out and puts the comment on its own line, which also makes the list break.

Files:

- reference `array_comment.rs`
- reference `issue-2446.rs`
- reference `issue-2761.rs`
- reference `issue-3198.rs`
- reference `issue-4643.rs`
- reference `issue-5011.rs`
- reference `issue-5042/multi-line_comment_with_trailing_comma.rs`
- reference `issue-5042/multi-line_comment_without_trailing_comma.rs`
- reference `issue-5042/single-line_comment_with_trailing_comma.rs`
- reference `issue-5042/single-line_comment_without_trailing_comma.rs`
- reference `issue-5852/default.rs`
- reference `issue-5852/issue_example.rs`
- reference `issue_4037.rs`
- reference `issue_5686.rs`
- reference `tuple.rs`

### Trailing comments not lined up

rustfmt:

```rust
    space: '·',   // U+00B7
    newline: '⏎', // U+23CE
```

Šanû:

```rust
    space: '·', // U+00B7
    newline: '⏎', // U+23CE
```

rustfmt lines up the trailing comments of the fields or arguments of one
list, and puts a comment on the next line under the one it continues. The
formatter puts one space before each.

Files:

- reference `cfg_if/detect/os/linux/aarch64.rs`
- reference `comment4.rs`
- reference `comments_unicode.rs`
- reference `issue-5042/multi-line_comment_with_trailing_comma.rs`
- reference `issue-5042/multi-line_comment_without_trailing_comma.rs`
- reference `issue_4037.rs`
- reference `target-only/fn-args-with-last-line-comment.rs`

### Lines of a block comment kept as written

rustfmt:

```rust
    /**Second comment.
    foo
    */
```

Šanû:

```rust
    /**Second comment.
foo
*/
```

rustfmt moves a block comment's later lines with its first. The formatter
keeps them as written, since a doc comment's lines are its text to Šanû's
check; for a plain block comment it is a gap.

Files:

- reference `6639-non-idempotent-block-doc-comments/inner-block-doc-comment.rs`
- reference `6639-non-idempotent-block-doc-comments/naive-outer-block-comment.rs`
- reference `6639-non-idempotent-block-doc-comments/outer-block-doc-comment.rs`
- reference `6639-non-idempotent-block-doc-comments/rustc-sample-1.rs`
- reference `6639-non-idempotent-block-doc-comments/rustc-sample-2.rs`
- reference `issue_4854.rs`

### Where `rustfmt::skip` reaches

rustfmt:

```rust
#[link_section=".vectors"]
#[cfg_attr(rustfmt, rustfmt::skip)]
```

Šanû:

```rust
#[link_section = ".vectors"]
#[cfg_attr(rustfmt, rustfmt::skip)]
```

rustfmt leaves all of a skipped item's attributes as written, honours a
skip inside `cfg_attr` on a statement, and reads `rustfmt::skip::macros`.
The formatter skips only what follows a plain `#[rustfmt::skip]`.

Files:

- reference `comment4.rs`
- reference `issue-3434/lib.rs`
- reference `issue-4398.rs`
- reference `target-only/issue-3717.rs`
- reference `target-only/skip.rs`

### One-off line breaks in signatures, bounds and `where` clauses

rustfmt:

```rust
fn pathological() -> impl use<
    'a,
    ...
> + Sized {
```

Šanû:

```rust
fn pathological() -> impl use<'a, 'a, ..., 'a>
    + Sized {
```

Each of these fixtures tests one layout rule of rustfmt that the formatter
lacks: `use<..>` bounds, a bound after a broken generic list, a `where`
clause rustfmt leaves on the item's line, a type alias with its `=` below,
a closure's parameters with attributes, const generic defaults that are
binary expressions.

Files:

- reference `fn-param-attributes.rs`
- reference `issue-4816/lib.rs`
- reference `issue_4636.rs`
- reference `precise-capturing.rs`
- reference `struct-field-attributes.rs`
- reference `target-only/issue_4850.rs`
- reference `target-only/issue_5691.rs`
- reference `target-only/style_edition/default.rs`
- reference `type-alias-where-clauses.rs`

### One-off line breaks in expressions

rustfmt:

```rust
let a = [(); const {
    let x = 1;
    x
}];
```

Šanû:

```rust
let a = [();
    const {
        let x = 1;
        x
    }];
```

Each of these fixtures tests one layout rule of rustfmt that the formatter
lacks or gets wrong: filled lists that stop a column short, a `vec![...]`
statement too long to fit, casts and constant types too long to fit,
`[x; const { .. }]`, deep parenthesised sums, struct pattern fields, a
destructuring assignment, an attribute on a block, a closure whose body is
an attributed `match`, `.0 .0` on tuples, a closure body that is a block
in a block, and an empty `for` body at deep indent.

Files:

- reference `assignment.rs`
- reference `expr-block.rs`
- reference `issue-3465.rs`
- reference `issue-6788.rs`
- reference `issue_3844.rs`
- reference `static.rs`
- reference `target-only/attrib-block-expr.rs`
- reference `target-only/issue-3741.rs`
- reference `target-only/issue-5009/6_deeply_nested_for_loop_with_connector_in_pattern.rs`
- reference `target-only/issue_3033.rs`
- reference `target-only/issue_3934.rs`
- reference `target-only/issue_4110.rs`
- reference `tuple.rs`

### Blank lines

rustfmt:

```rust
extern "C" {

    #[link_name = "actual_symbol_name"] // inline comment
```

Šanû:

```rust
extern "C" {
    #[link_name = "actual_symbol_name"] // inline comment
```

rustfmt keeps a blank line after the `{` of an `extern` block and blank
lines after a frontmatter block; the formatter drops them.

Files:

- reference `frontmatter_spaced.rs`
- reference `struct-field-attributes.rs`
- reference `target-only/issue_4573.rs`
