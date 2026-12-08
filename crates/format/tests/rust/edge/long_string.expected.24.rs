fn f() {
  let reason = "the formatter changed the code at this line, so the file is shown as written";
  eprintln!(
    "{}",
    reason
  );
}
