// What the user is doing all of this for, at the top of each step. They have written
// it on Home, where it waits for them.

import { useDraft } from "../chat/data/talk.ts";
import { NEW } from "../home/new-session.ts";
import "./setup.css";

/** "For: Discounted carts are sometimes a cent out", on one line. */
export function ForWork() {
  const work = useDraft(NEW).trim().replace(/\s+/g, " ");
  if (work === "") return null;
  return (
    <span className="for-work" title={work}>
      For: <bdi>{work}</bdi>
    </span>
  );
}
