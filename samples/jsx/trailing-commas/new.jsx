const Map = ({ rivers, roads, }) => (
  <Sheet
    layers={[
      rivers,
      roads,
    ]}
    style={{ width: 100, height: 90, }}
  />
);
