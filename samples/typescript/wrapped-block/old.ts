export async function paint(wall: Wall, tins: Tin[]): Promise<void> {
  const colour: Colour = tins[0].colour;
  await wall.sand();
  await wall.coat(colour, { layers: 2 });
}
