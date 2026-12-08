// Shows the next high tide for one port.
export function Tide({ port }: { port: Port }) {
  // In metres.
  const height = useHeight(port);
  return (
    <output>
      {/* Round it down, as the gauge is very rough */}
      {height.toFixed(1)}
    </output>
  );
}
