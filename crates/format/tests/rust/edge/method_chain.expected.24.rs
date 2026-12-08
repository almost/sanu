fn f(
  items: &[Item],
) -> Vec<String> {
  items
    .iter()
    .filter(|item| item
      .visible)
    .map(|item| item
      .name
      .to_uppercase())
    .collect()
}
