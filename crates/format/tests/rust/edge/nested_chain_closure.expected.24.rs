fn f(
  node: Node,
) -> Option<Range> {
  node.parent()
    .and_then(
      ast::ExprStmt::cast,
    )
    .map(|stmt| stmt
      .syntax()
      .text_range())
}
