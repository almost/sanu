#[test]
fn t() {
  assert_eq!(
    result.status,
    "changed",
    "expected a changed file for {path}"
  );
  let message = format!(
    "rustfmt refused {} at width {}",
    path.display(),
    width
  );
}
