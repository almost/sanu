function bake(flour, water) {
  const loaf = mix(
    flour,
    water,
    { salt: 10, yeast: 5 },
    () => oven.heat(220),
  );
  return loaf;
}
