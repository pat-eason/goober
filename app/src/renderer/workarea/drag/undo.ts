// How somebody takes a move back: in the message about it, or with Command Z. The
// menu bar has this key for text, and keeps it for everything else: the page is
// asked first, and says nothing when there is no move to take back.

import { useEffect, useRef } from "react";
import { toast } from "../../settings/parts/messages.ts";
import type { Area } from "../data/area.ts";
import { isTextField } from "../keyboard.ts";
import { lastMove, type Made } from "./moves.ts";

/** Whoever comes back later has forgotten what they moved. */
const WITHIN = 60_000;

/** Takes the message about a move away, once it is undone in another way. */
const messages = new WeakMap<Made, () => void>();

export function tellOf(
  made: Made,
  text: string,
  undo: () => Promise<unknown>,
): void {
  messages.set(made, toast({ text, undo }));
}

export const isUndoKey = (
  event: Pick<
    KeyboardEvent,
    "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"
  >,
): boolean =>
  event.key.toLowerCase() === "z" &&
  event.metaKey &&
  !event.ctrlKey &&
  !event.altKey &&
  !event.shiftKey;

export function useUndoKey(area: Area, undo: (made: Made) => void): void {
  const now = useRef(undo);
  now.current = undo;
  useEffect(() => {
    let typed = Number.NEGATIVE_INFINITY;
    const onInput = () => {
      typed = performance.now();
    };
    const onKey = (event: KeyboardEvent) => {
      if (!isUndoKey(event) || event.defaultPrevented || event.repeat) return;
      if (document.querySelector("dialog[open], .work-popover:popover-open"))
        return;
      const last = lastMove(area, WITHIN);
      if (last === undefined) return;
      // Whatever was done last is undone, and this can be words in a field.
      if (isTextField(event.target) && typed > last.at) return;
      event.preventDefault();
      messages.get(last)?.();
      now.current(last);
    };
    window.addEventListener("input", onInput, true);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("input", onInput, true);
      window.removeEventListener("keydown", onKey);
    };
  }, [area]);
}
