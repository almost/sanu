function ferry(queue) {
  while (deck.hasRoom()) {
    try {
      const car = queue.shift();
      deck.load(car);
      deck.tie(car, { ropes: 4 });
    } finally {
      deck.closeGate();
    }
  }
  return deck;
}
