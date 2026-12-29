// Whether somebody had the time to see what they are about to press. A list
// changes: what was under the pointer a moment ago can be another thing by the
// time of the click. So a button in it counts once it has been in view, in its
// place, in a window that is in front. A number key counts after a longer time,
// because nobody has to look at anything to press it.

import { type RefObject, useEffect, useRef, useState } from "react";

/** For a click, and for Return or Space with the button in focus. */
export const TO_PRESS_MS = 500;
/** For a number, counted from when all that it decides on is in view. */
export const TO_READ_MS = 1_000;

/** As much as a place can change by rounding. */
const SAME_PLACE = 1;

interface Spot {
  x: number;
  y: number;
}

/** Counts how long something has been in one place, for as long as it is seen. */
export class Look {
  #since: number | undefined;
  #at: Spot = { x: 0, y: 0 };
  readonly #clock: () => number;

  constructor(clock: () => number = () => performance.now()) {
    this.#clock = clock;
  }

  begins(at: Spot): void {
    this.#since = this.#clock();
    this.#at = { x: at.x, y: at.y };
  }

  ends(): void {
    this.#since = undefined;
  }

  lasted(ms: number, at: Spot): boolean {
    if (this.#since === undefined) return false;
    const isThere =
      Math.abs(at.x - this.#at.x) < SAME_PLACE &&
      Math.abs(at.y - this.#at.y) < SAME_PLACE;
    return isThere && this.#clock() - this.#since >= ms;
  }
}

/** Places along the upper and the lower edge, away from round corners. */
const ACROSS = [0.1, 0.5, 0.9];
const INSIDE = 2;

/**
 * Whether nothing of it is cut off and nothing is over it: what one would touch
 * at its edges is the thing itself. This also knows about dialogs, messages, and
 * the message box that stays in view.
 */
function isAllInView(element: HTMLElement): boolean {
  const { x, y, width, height } = element.getBoundingClientRect();
  const edges = [y + INSIDE, y + height - INSIDE];
  return edges.every((edge) =>
    ACROSS.every((share) =>
      element.contains(document.elementFromPoint(x + share * width, edge)),
    ),
  );
}

/**
 * Follows what `ref` is on. `what` is another one when something else is to be
 * read there, and the time begins anew. `isReady` is for drawing. Whoever acts
 * asks `check`, which also sees what no event tells: that it has moved.
 */
export function useTimeToLook(
  ref: RefObject<HTMLElement | null>,
  what: string,
  ms: number,
): { isReady: boolean; check: () => boolean } {
  // What it is that was seen for long enough. Another one in its place is not
  // ready for even the moment until the browser says that it is in view.
  const [seen, setSeen] = useState<string>();
  const [look] = useState(() => new Look());
  const again = useRef(() => {});

  useEffect(() => {
    const element = ref.current;
    if (element === null) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const begin = () => {
      clearTimeout(timer);
      look.ends();
      setSeen(undefined);
      if (!document.hasFocus() || !isAllInView(element)) return;
      look.begins(element.getBoundingClientRect());
      timer = setTimeout(() => setSeen(what), ms);
    };
    again.current = begin;
    // It says how things are now, and then whenever a part more or less of it is
    // in view, also when that is because of something else on the page.
    const observer = new IntersectionObserver(begin, {
      threshold: [0, 0.25, 0.5, 0.75, 0.9, 1],
    });
    observer.observe(element);
    const size = new ResizeObserver(begin);
    size.observe(element);
    const events = ["focus", "blur", "resize"];
    for (const event of events) window.addEventListener(event, begin);
    // It doesn't bubble, and any of the things around this one can scroll. What is
    // beside it doesn't move it.
    const scrolls = ({ target }: Event) => {
      if (target instanceof Node && target.contains(element)) begin();
    };
    document.addEventListener("scroll", scrolls, true);
    return () => {
      clearTimeout(timer);
      observer.disconnect();
      size.disconnect();
      look.ends();
      for (const event of events) window.removeEventListener(event, begin);
      document.removeEventListener("scroll", scrolls, true);
    };
  }, [ref, what, ms, look]);

  const check = () => {
    const element = ref.current;
    if (element === null) return false;
    const place = element.getBoundingClientRect();
    if (look.lasted(ms, place) && isAllInView(element)) return true;
    // It has moved since, or something is over it now. When it is only too early,
    // the time goes on.
    if (!look.lasted(0, place)) again.current();
    return false;
  };
  return { isReady: seen === what, check };
}
