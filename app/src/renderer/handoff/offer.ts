// What can be done when the chosen tool is open in the folder already. A second one
// beside it is seldom what the user wants, so the first thing to do is to send the text
// to that one. Which run that is and what it can take is up to the engine.

import type { HandoffPreview } from "@goober/protocol";
import { momentOf } from "../tasks/when.ts";
import { OPEN, RUNNING } from "./words.ts";

export interface Offer {
  /** How it stands with that tool, in one sentence. */
  title: string;
  /** What comes of a click, or what to do first. */
  words: string[];
  /** What the button says that sends it. Undefined when nothing can be sent now. */
  send: string | undefined;
  /** Another one can be started beside it. Not while something is at work there. */
  another: boolean;
  /** To see what it does, or what it asks. */
  show: boolean;
}

/** Undefined when none is open there. `title` is what the tab of that one says. */
export function offerOf(
  { open, running }: Pick<HandoffPreview, "open" | "running">,
  title: string | undefined,
  now: number,
): Offer | undefined {
  if (open === null) return undefined;
  const { run, can_send: canSend, how, reason, by_hand: byHand } = open;
  const { tool } = run;
  const isFree = running === null;
  const which = open.is_one_of_several
    ? [OPEN.oneOf(title, momentOf(run.created_at, now))]
    : [];
  const rest = { send: undefined, another: isFree, show: true };
  if (canSend && how === "now") {
    const isInterrupted = reason === "interrupted";
    return {
      title: isInterrupted ? OPEN.interrupted(tool) : OPEN.idle(tool),
      words: [...which, ...(isInterrupted ? [OPEN.goesOn] : []), OPEN.typed],
      send: OPEN.send(tool),
      another: isFree,
      // Of several, somebody may want to see which one it is.
      show: open.is_one_of_several,
    };
  }
  if (canSend) {
    const isAllDone = reason?.startsWith("background_");
    return {
      ...rest,
      title: RUNNING.title(tool),
      words: [isAllDone ? OPEN.whenAllDone : OPEN.whenDone],
      send: OPEN.sendLater,
    };
  }
  if (reason === "needs_you")
    return { ...rest, title: OPEN.asks(tool), words: [OPEN.answer] };
  if (reason === "errored")
    return { ...rest, title: OPEN.errored(tool), words: [OPEN.look] };
  return {
    ...rest,
    title: isFree ? OPEN.byHand(tool) : RUNNING.title(tool),
    words: [byHand === "conversation_unknown" ? OPEN.unknown : OPEN.cannot],
  };
}
