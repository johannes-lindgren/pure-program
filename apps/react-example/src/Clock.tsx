import { useEffect, useRef, useState } from "react";

let opened = 0;

const timeNow = (): string => new Date().toLocaleTimeString();

/** Fine: it reads the clock in an effect, and changes its ref in an event handler. */
export const Clock = () => {
  const [time, setTime] = useState("");
  const stopped = useRef(false);

  useEffect(() => {
    const timer = setInterval(() => {
      if (!stopped.current) setTime(timeNow());
    }, 1000);
    return () => clearInterval(timer);
  }, []);

  return (
    <p>
      Time: {time}{" "}
      <button
        onClick={() => {
          stopped.current = !stopped.current;
        }}
      >
        Stop or continue
      </button>
    </p>
  );
};

// Each component below is a mistake: what it shows does not only depend on props and state.

/** The side effect is in a function that it calls. */
export const FrozenClock = () => <p>Time: {timeNow()}</p>;

/** React does not know when `opened` changes. */
export const OpenedCount = () => (
  <details
    onToggle={() => {
      opened++;
    }}
  >
    <summary>Opened {opened} times</summary>
  </details>
);

/** Changing a ref does not render the component again. */
export const RefCount = () => {
  const count = useRef(0);
  return <button onClick={() => count.current++}>Ref: {count.current}</button>;
};
