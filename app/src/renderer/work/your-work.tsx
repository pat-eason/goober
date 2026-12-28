// The work in every project on Home, with what needs the user first. The order
// stays as it was when the screen opened, so that no line moves away from under the
// pointer. The marks say what has changed since.

import { useEffect, useId, useState } from "react";
import { useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { recentSessions } from "../session/state.tsx";
import { useGoingOn } from "./going-on.ts";
import { askedOf, useKnowsRuns, useWork } from "./lines.ts";
import { type Line, WorkLine, WorkList } from "./list.tsx";
import { NewWork } from "./new-work.tsx";
import { QUIET_RANK } from "./state.ts";
import { WORK } from "./words.ts";

/** Lines on the screen. */
const SHOWN = 8;

const rankOf = ({ state }: Line) => state?.rank ?? QUIET_RANK;

const placeIn = (order: readonly string[], { project }: Line): number => {
  const at = order.indexOf(project.id);
  return at < 0 ? order.length : at;
};

/** New ones come after those that have a place. */
function useOrder(lines: readonly Line[], isKnown: boolean): readonly Line[] {
  const [order, setOrder] = useState<readonly string[]>();
  const found = lines.toSorted((a, b) =>
    order ? placeIn(order, a) - placeIn(order, b) : rankOf(a) - rankOf(b),
  );
  const ids = found.map(({ project }) => project.id);
  if (isKnown && ids.join() !== order?.join()) setOrder(ids);
  return found;
}

export function YourWork() {
  const heading = useId();
  const { lines: all, isKnown, now } = useWork();
  const lines = useOrder(all, isKnown);
  if (lines.length === 0) return null;
  const shown = lines.slice(0, SHOWN);
  const asked = askedOf(shown);
  return (
    <section className="home-work" aria-labelledby={heading}>
      <div className="home-work-head">
        <h2 id={heading}>{WORK}</h2>
        <NewWork />
      </div>
      <div aria-busy={!isKnown}>
        <WorkList>
          {shown.map((line) => (
            <WorkLine
              key={line.project.id}
              line={line}
              asks={asked.has(line.project.id)}
              now={now}
            />
          ))}
        </WorkList>
      </div>
      {lines.length > SHOWN && (
        <a className="home-more" href={placeOf.everything}>
          All {lines.length} projects
        </a>
      )}
    </section>
  );
}

/**
 * Whether anything is at work, as it was when the screen opened: what takes up room
 * only on a quiet day doesn't come and go meanwhile. Undefined until it is known.
 */
export function useIsBusy(): boolean | undefined {
  const goesOn = useGoingOn();
  const projects = useAll("projects");
  const isKnown = useKnowsRuns();
  const [isBusy, setBusy] = useState<boolean>();
  useEffect(() => {
    if (!isKnown || isBusy !== undefined) return;
    // A reply that has just ended still counts as one. The answer that says so is on
    // its way then, and brings us here again.
    if (!recentSessions.isFresh()) return;
    const all = [...projects.keys()].map((id) => goesOn(id));
    setBusy(
      all.some(({ runs, writing }) => runs.length > 0 || writing !== undefined),
    );
  }, [isKnown, isBusy, goesOn, projects]);
  return isBusy;
}
