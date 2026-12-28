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

/** What an agent is at before there is a word of its reply. */
export type At =
  | "thinks"
  /** Its last request had something of the project in it. */
  | "reads"
  /** It has no place yet among the few replies that are written at once on a plan. */
  | "in line"
  /** A question to the user is open before it goes on. */
  | "asks";

const WORDS: Readonly<Record<At, string>> = {
  thinks: "is thinking",
  reads: "is reading files",
  "in line": "waits for another reply",
  asks: "waits for your answer",
};

/** That, and for how long once that is worth knowing. */
export function Thinking({ since, at }: { since: number; at: At }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const seconds = Math.floor((now - since) / 1000);
  return (
    <span className="note">
      {WORDS[at]}
      {seconds >= SOON_S && at !== "asks" && (
        <span className="thinking-time" aria-hidden="true">
          , {nameOfTime(seconds)}
        </span>
      )}
    </span>
  );
}
