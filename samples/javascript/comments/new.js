/**
 * Wind the clock by hand.
 * @param {Clock} clock the clock
 * @param {number} turns how far to wind it
 */
function wind(clock, turns) {
  clock.spring += turns; /* whole turns */
  // Stop well before the spring breaks.
  return clock;
}
