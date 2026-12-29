// Whoever has done one step before the first answer goes straight on to the next
// one that is missing, and not to Home in between. Every step leads back to Home
// when it is done and when it isn't, so Home sees which of the two it was: more is
// there than before. Whoever comes back without that finds what is left.

import { type ReactNode, useEffect, useRef, useState } from "react";
import { usePhase } from "../nav/data/workspace.ts";
import { goTo, here } from "../nav/places.ts";
import { parseRoute } from "../shell/routes.ts";
import { useSetup } from "./data.ts";
import { countDone, sayWhere, stepAt } from "./steps.ts";
import { type Open, wayTo } from "./words.ts";

/** How many were done when the user left for a step. Undefined: for none. */
let before: number | undefined;

/** The user goes to a step from here. */
const leaveFor = ({ steps }: Open): void => {
  before = countDone(steps);
};

/** Where the first thing is that is missing. Undefined when nothing is. */
function nextOf({ steps }: Open): string | undefined {
  const next = steps.find(({ state }) => state === "next");
  return next && wayTo(next.id);
}

/** To the first thing that is missing, and from there on to the others. */
export function goOn(setup: Open): void {
  const href = nextOf(setup);
  if (href === undefined) return;
  leaveFor(setup);
  goTo(href);
}

/** The user has made a choice there, maybe one that they had made before. */
export const chosenThere = (): void => {
  before = -1;
};

const stepOf = (address: string) => {
  const { screen, rest } = parseRoute(address);
  return stepAt([screen, ...rest]);
};

/** Whether the screen before this one was a step, and not something else. */
function isFromStep(): boolean {
  const { currentEntry } = navigation;
  const last = navigation.entries()[(currentEntry?.index ?? 0) - 1]?.url;
  return Boolean(last) && stepOf(new URL(last as string).hash) !== undefined;
}

/** Around Home. */
export function GoOn({ children }: { children: ReactNode }) {
  const [left, setLeft] = useState(() => (isFromStep() ? before : undefined));
  // Without an engine nobody knows what is there, and Home says that.
  if (usePhase() !== "ready" || left === undefined) return children;
  const stay = () => {
    before = undefined;
    setLeft(undefined);
  };
  return <Look before={left} stay={stay} />;
}

function Look({ before, stay }: { before: number; stay: () => void }) {
  const setup = useSetup();
  if (setup.state === "asking") return null;
  if (setup.state === "over" || countDone(setup.steps) <= before)
    return <Now does={stay} />;
  return <Leave setup={setup} stay={stay} />;
}

function Leave({ setup, stay }: { setup: Open; stay: () => void }) {
  const href = nextOf(setup);
  // Everything is there, or something has to be brought back first.
  if (href === undefined || stepOf(href) === undefined)
    return <Now does={stay} />;
  return (
    <Now
      key={href}
      does={() => {
        leaveFor(setup);
        // Going back leads to the step before, and not here.
        location.replace(href);
      }}
    />
  );
}

/** Does it once, as soon as it is there. */
function Now({ does }: { does: () => void }) {
  const first = useRef(does);
  useEffect(() => first.current(), []);
  return null;
}

/**
 * "2 of 3", above the heading of a step. Nothing on other pages, and nothing once
 * all of that is over.
 */
export function WhereInSteps() {
  const setup = useSetup();
  const step = stepAt(here());
  if (setup.state !== "open" || step === undefined) return null;
  return <span className="step-where">{sayWhere(step)}</span>;
}

/** For the way back to Home from elsewhere: ", 2 of 3 done". */
export function SetupCount() {
  const setup = useSetup();
  if (setup.state !== "open" || stepAt(here()) !== undefined) return null;
  const { steps } = setup;
  return `, ${countDone(steps)} of ${steps.length} done`;
}
