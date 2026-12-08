function patch(quilt, squares) {
  const rows = [];
  for (const square of squares) rows.push(sew(square));
  return quilt.join(rows);
}
