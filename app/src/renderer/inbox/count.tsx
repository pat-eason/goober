// How many things wait, in the top bar of every screen. It is a number that
// changes, and nothing more: it takes no keyboard and opens nothing by itself.

import { useEffect, useRef } from "react";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { useInbox } from "./data/inbox.ts";
import "./inbox.css";
import { StateOfAll } from "./state.tsx";
import { showWaiting } from "./view.ts";
import { headline } from "./words.ts";

export function WaitingCount() {
  const inbox = useInbox();
  const open = inbox?.count.open;
  const before = useRef(open);
  useEffect(() => {
    // Only more of them is news. Whoever has answered one knows that.
    if (open !== undefined && open > (before.current ?? 0))
      announce(headline(open));
    before.current = open;
  }, [open]);
  if (inbox === undefined || open === undefined || open === 0) return null;
  const says = `${open.toLocaleString("en")} waiting`;
  return (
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
      {says}
    </ButtonLink>
  );
}
