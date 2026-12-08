fn f() -> Vec<(
  &'static str,
  Kind,
)> {
  vec![
    (
      "preproc_region",
      Kind::String
    ),
    (
      "preproc_warning",
      Kind::String
    ),
    (
      "comment",
      Kind::Comment
    ),
  ]
}
