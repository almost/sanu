function Shelf({ jars }) {
  // Jam goes at the top.
  return (
    <ul>
      {/* One row for each jar */}
      {jars.map((jar) => <li key={jar.id}>{jar.label}</li>)}
    </ul>
  );
}
