export async function paint(wall: Wall, tins: Tin[]): Promise<void> {
  if (tins.length > 0) {
    await withLadder(async (ladder: Ladder) => {
      const colour: Colour = tins[0].colour;
      await wall.sand();
      await wall.coat(colour, { layers: 2 });
    });
  }
}
