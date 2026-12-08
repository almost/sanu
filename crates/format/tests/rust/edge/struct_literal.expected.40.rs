fn f() -> Entry {
  Entry {
    matcher: MatcherKind::Grammar(
      difftastic_matching::Language::JavaScript,
    ),
    normalise:
      csharp_string_line_endings,
  }
}
