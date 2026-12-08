function Shelf({ jars }) {
  // Jam and honey go at the top.
  return (
    <ul>
      {jars.map((jar) => <li key={jar.id}>{jar.label /* in ink */}</li>)}
      {/* One row for each full jar */}
    </ul>
  );
}
