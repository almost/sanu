function knit(wool) {
  const rows = [;
  while (wool.left > 0) rows.push(wool.take(40));
  return rows.reverse();
}
