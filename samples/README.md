# Samples

Pairs of files to compare. Each `<language>/<name>/` holds the old file, the new
one, and `difft.txt`, which is what the `difft` program says about them.

We wrote every sample here by hand. None of them comes from another project. If you ever take a sample from an open project, put its source (the
repository and the commit) and its licence in a file beside it.

`bin/parity --save` writes `difft.txt`, so never edit it. It gives the language
(or why difft compared lines), the status, and then each token that changed:

```
new 5:14-16 normal "25"
```

This is the side, the line, the columns where the token starts and ends, its kind
and its text. Lines and columns count from 0, and columns count bytes. Words that
did not change, inside a string, a comment or a line that did, are in the list
too, as difft's JSON does not tell them apart. For a file that is new or gone, or
a change of layout only, difft lists no tokens.

A language with no difftastic grammar (HTML) has no `difft.txt`, as `difft` cannot
say anything about it. `bin/parity` and `samples.rs` leave `samples/html/` out, and
`crates/sanu/tests/html_samples.rs` checks each pair instead.
