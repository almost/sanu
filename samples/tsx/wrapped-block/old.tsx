export function Ticket({ seat }: { seat: Seat }) {
  return (
    <section>
      <strong>{seat.row}</strong>
      <em>{seat.number}</em>
    </section>
  );
}
