// How many things wait, in the top bar of every screen, with the way to the next
// one and the way back from there. It is a number that changes, and nothing more:
// it takes no keyboard and opens nothing by itself.

import { type ReactNode, useEffect, useRef, useState } from "react";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import { Button, ButtonLink } from "../settings/parts/parts.tsx";
import { useInbox } from "./data/inbox.ts";
import "./inbox.css";
import { pressNext } from "./next.ts";
import { Dot } from "./state.tsx";
import { showWaiting } from "./view.ts";
import { useIsVisit } from "./visit.ts";
import { headline, inShort, tallyOf } from "./words.ts";

export function WaitingCount() {
  const inbox = useInbox();
  const isVisit = useIsVisit();
  const open = inbox?.count.open ?? 0;
  const tally = tallyOf(inbox?.items ?? [], open);
  const says = headline(tally);
  const before = useRef(inbox?.count.open);
  useEffect(() => {
    if (inbox === undefined) return;
    // Only more of them is news. Whoever has answered one knows that.
    if (open > (before.current ?? 0)) announce(says);
    before.current = open;
  }, [inbox, open, says]);
  const { waiting, toSee } = inShort(tally);
  const came = useCame(inbox && tally.waiting);
  // Its name begins with what is on it: whoever talks to the Mac says what they see.
  const shown = [waiting, toSee].filter((words) => words !== undefined);
  return (
    <>
      {/* The first one, so that the others stay where they are. */}
      {isVisit && (
        <Step
          shortcut="Meta+["
          sign="⌘["
          title="To where you were"
          go={() => history.back()}
        >
          Back
        </Step>
      )}
      {inbox !== undefined && open > 0 && (
        <>
          <ButtonLink
            weight="quiet"
            href={placeOf.home}
            aria-label={`${shown.join(", ")}. Show the first one`}
            title={says}
            data-waiting-count={open}
            onClick={(event) => {
              event.preventDefault();
              showWaiting();
            }}
          >
            {waiting !== undefined && (
              <span className="waiting-part">
                <Dot key={came} isWaiting isNew={came > 0} />
                <Shortened words={waiting} />
              </span>
            )}{" "}
            {toSee !== undefined && (
              <span className="waiting-part" data-quiet="">
                <Dot isWaiting={false} />
                <Shortened words={toSee} />
              </span>
            )}
          </ButtonLink>
          <Step
            data-next=""
            shortcut="Meta+U"
            sign="⌘U"
            title="Go to the next one, Command and U"
            go={pressNext}
          >
            Next<span className="unseen"> one that waits</span>
          </Step>
        </>
      )}
    </>
  );
}

/**
 * How often one more has begun to wait while this was on the screen. Several at once
 * are one, and what was there from the beginning is none.
 */
function useCame(waiting: number | undefined): number {
  const [came, setCame] = useState({ times: 0, waiting });
  if (came.waiting === waiting) return came.times;
  const isMore = came.waiting !== undefined && (waiting ?? 0) > came.waiting;
  const next = { times: came.times + (isMore ? 1 : 0), waiting };
  setCame(next);
  return next.times;
}

/** The number, and what it is of where there is room for that. */
const Shortened = ({ words }: { words: string }) => {
  const [number, ...rest] = words.split(" ");
  return (
    <span>
      {number}
      <span className="waiting-word"> {rest.join(" ")}</span>
    </span>
  );
};

/** A button that does the same as its key, with the keyboard where it is. */
function Step({
  shortcut,
  sign,
  go,
  children,
  ...rest
}: {
  shortcut: string;
  /** The same on the button. */
  sign: string;
  title: string;
  go: () => void;
  children: ReactNode;
  "data-next"?: "";
}) {
  return (
    <Button
      {...rest}
      weight="quiet"
      aria-keyshortcuts={shortcut}
      onMouseDown={(event) => event.preventDefault()}
      onClick={go}
    >
      <span>{children}</span>
      <span className="waiting-key" aria-hidden="true">
        {sign}
      </span>
    </Button>
  );
}
