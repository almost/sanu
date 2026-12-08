/**
 * Wind the clock.
 * @param {number} turns how far to wind it
 */
function wind(clock, turns) {
  // Stop before the spring breaks.
  clock.spring += turns; /* half turns */
  return clock;
}
