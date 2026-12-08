/** A bell in the tower. */
interface Bell {
  // In kilograms.
  weight: number;
  note: string; // such as "A"
}
// @ts-ignore
ring(bell);
