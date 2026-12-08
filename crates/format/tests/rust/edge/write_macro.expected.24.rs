fn f(
  f: &mut Formatter,
) -> FormatResult<()> {
  match comment
    .lines_before
  {
    0 => write!(
      f,
      [space()]
    )?,
    _ if comment
      .is_trailing =>
      write!(
        f,
        [
          soft_line_break_or_space()
        ]
      )?,
    _ => write!(
      f,
      [
        hard_line_break()
      ]
    )?,
  }
  Ok(())
}
