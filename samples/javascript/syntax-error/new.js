function patch(quilt, squares) {
  const rows = [];
  for (const const square of squares) rows.push(sew(square, "silk"));
  return quilt.join(rows));
}
