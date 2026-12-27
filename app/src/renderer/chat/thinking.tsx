// Where an agent's words will be, from the moment it is asked until the first of
// them is there. It moves, so nobody takes it for something that has stopped,
// and after a few seconds it says for how long it has been.

import { useEffect, useState } from "react";
import "./thinking.css";

/** Before that it is what anybody expects. */
const SOON_S = 5;

/** The lines of a text that isn't there yet. Words beside it have to say so. */
export const Skeleton = ({ lines = 3 }: { lines?: 1 | 2 | 3 }) => (
  <div className="skeleton" aria-hidden="true">
    {["first", "second", "third"].slice(0, lines).map((line) => (
      <span key={line} />
    ))}
  </div>
);

export function nameOfTime(seconds: number): string {
  if (seconds < 60) return `${seconds} s`;
  return `${Math.floor(seconds / 60)} min ${seconds % 60} s`;
}

/**
 * "is thinking", and for how long once that is worth knowing. `waits` is for one
 * that has no place yet among the few replies that are written at once on a plan.
 */
export function Thinking({ since, waits }: { since: number; waits: boolean }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const seconds = Math.floor((now - since) / 1000);
  return (
    <span className="note">
      {waits ? "waits for another reply" : "is thinking"}
      {seconds >= SOON_S && (
        <span className="thinking-time" aria-hidden="true">
          , {nameOfTime(seconds)}
        </span>
      )}
    </span>
  );
}
