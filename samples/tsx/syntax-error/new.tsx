export const Door = ({ locked }: DoorProps) => (
  <button disabled={locked}}>
    Open the front door
  </button>
));
