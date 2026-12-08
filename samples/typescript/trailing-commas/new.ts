enum Suit {
  Cups,
  Coins,
  Swords,
}
type Hand = [
  Card,
  Card,
  Card,
];
function deal<T extends Card,>(pack: T[], players: number,): Map<string, T> {
  return split(pack, players,);
}
