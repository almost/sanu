export const Door = ({ locked }: DoorProps) => (
  <button disabled={locked}>
    Open the door
  </button>
);
