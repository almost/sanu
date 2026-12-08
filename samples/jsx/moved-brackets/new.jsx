export const Lamp = ({ on, colour }) => (
  <Bulb
    on={on}
    colour={colour}
    watts={60}
    onClick={() => toggle(on)}
  />
);
