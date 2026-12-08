fn f() -> bool {
  if comment.position
    == Position::OwnLine
    && previous.to_token
      == j
    && !comment
      .is_trailing
  {
    return true;
  }
  false
}
