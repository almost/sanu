# C# test set

- `reference/`: CSharpier 1.4.2's own formatting fixtures, a link to
  `vendor/csharpier-tests` (MIT, commit 611c9381, from https://github.com/belav/csharpier,
  `Src/CSharpier.Tests/FormattingTests/TestFiles/cs`). `imports/manifest.toml`
  records the commit and the licence; `bin/vendor` keeps the copy exact.
- `edge/`: our own small cases, one `.cs` input each, one for every C# case we
  found hard. `NAME.expected.cs` is what CSharpier 1.4.2 gives at width
  100. Write them with `bin/format-compare csharp --write-expected`. A file
  with no expected file is one CSharpier refuses (a syntax error).
- `real.toml`: files from dotnet/runtime, as commit and path. Nothing is copied;
  the harness reads them with `git show` from a clone of dotnet/runtime.

## CSharpier's fixture format

Each fixture is `NAME.test`, which holds the input. When `NAME.expected.test`
sits beside it, that is the expected output. When it does not, the input is
its own expected output (it is already formatted). `.actual.test` files are
what its tests write; there are none here. CSharpier's test also parses the
expected and the actual output and compares the trees.

Its tests use one printer option set: width 100 (`PrinterOptions.WidthUsedByTests`),
spaces, an indent of 4, and the end of line of the input. A name ending `_Tabs`
turns tabs on. Those files (10 with their expected files) are left out here,
as our formatter indents with spaces only. Nothing else is set; CSharpier has
no option that changes the tokens. Its folders `csx`, `xml_ignore` and
`xml_strict` (C# scripts and XML) are not taken.
