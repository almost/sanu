export function Ticket({ seat }: { seat: Seat }) {
  if (!seat.free) {
    return null;
  }
  return (
    <Suspense fallback={<Spinner />}>
      <section>
        <strong>{seat.row}</strong>
        <em>{seat.number}</em>
      </section>
    </Suspense>
  );
}
