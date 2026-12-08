/** A bell in the north tower. */
interface Bell {
  /* In tonnes. */
  weight: number;
  // Such as "A".
  note: string;
}
// @ts-expect-error
ring(bell);
