type Tone = "warm" | "cold";
const Notice = ({ tone }: { tone: Tone }) => (
  <p className={`notice ${tone} wide`} lang='en'>
    The pool is closed for cleaning today
  </p>
);
