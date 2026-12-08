function knit(wool) {
  const rows = [];
  while (wool.left > 0) rows.push(wool.take(30));
  return rows;
}
