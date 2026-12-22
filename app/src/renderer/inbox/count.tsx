// How many things wait, in the top bar of every screen, with the way to the next
// one and the way back from there. It is a number that changes, and nothing more:
// it takes no keyboard and opens nothing by itself.

import { type ReactNode, useEffect, useRef } from "react";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import { Button, ButtonLink } from "../settings/parts/parts.tsx";
import { useInbox } from "./data/inbox.ts";
import "./inbox.css";
import { pressNext } from "./next.ts";
import { StateOfAll } from "./state.tsx";
import { showWaiting } from "./view.ts";
import { useIsVisit } from "./visit.ts";
import { headline } from "./words.ts";

export function WaitingCount() {
  const inbox = useInbox();
  const isVisit = useIsVisit();
  const open = inbox?.count.open ?? 0;
  const before = useRef(inbox?.count.open);
  useEffect(() => {
    if (inbox === undefined) return;
    // Only more of them is news. Whoever has answered one knows that.
    if (open > (before.current ?? 0)) announce(headline(open));
    before.current = open;
  }, [inbox, open]);
  const says = `${open.toLocaleString("en")} waiting`;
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
            aria-label={`${says} for you. Show the first one`}
            title={headline(open)}
            data-waiting-count={open}
            onClick={(event) => {
              event.preventDefault();
              showWaiting();
            }}
          >
            <StateOfAll of={inbox.items} />
            <span>
              {open.toLocaleString("en")}
              <span className="waiting-word"> waiting</span>
            </span>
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
