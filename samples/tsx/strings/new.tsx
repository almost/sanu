type Tone = "warm" | "cool";
const Notice = ({ tone }: { tone: Tone }) => (
  <p className={`notice ${tone} narrow`} lang="en">
    The small pool is closed for repairs today
  </p>
);
