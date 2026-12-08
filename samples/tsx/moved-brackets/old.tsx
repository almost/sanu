export const Dial = (props: DialProps) => <Meter<number> value={props.value} least={0} most={100} format={(n: number) => n.toFixed(1)} />;
