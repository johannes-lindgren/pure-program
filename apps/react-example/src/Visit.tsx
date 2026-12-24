import { useRef, useState } from "react";
import { visitStart } from "./visits.js"; // Mistake: this import has side effects.
import { startVisit, UNITS } from "./visitTimer.js";

export const Visit = () => {
  const timer = useRef<() => number>(undefined);
  const [seconds, setSeconds] = useState(0);

  const measure = () => {
    timer.current ??= startVisit();
    setSeconds(Math.round(timer.current() / UNITS.get("s")!));
  };

  return (
    <p>
      Visit since {visitStart()}, timed for {seconds} s. <button onClick={measure}>Time</button>
    </p>
  );
};
