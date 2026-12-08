function ferry(queue) {
  const car = queue.shift();
  deck.load(car);
  deck.tie(car, { ropes: 4 });
  return deck;
}
