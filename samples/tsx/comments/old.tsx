// Shows the tide for one port.
export function Tide({ port }: { port: Port }) {
  const height = useHeight(port); // in metres
  return (
    <output>
      {/* Round it, as the gauge is rough */}
      {height.toFixed(1)}
    </output>
  );
}
