// What was on the screen, and the way to what was not. The bar is over the end of
// the page, so nothing behind it counts.

import { type RefObject, useEffect, useRef } from "react";

/** At the end of something that has to be read, for as long as it was not. */
const UNREAD = "[data-unread]";

/**
 * For what has such ends in it, each with a name in `data-end`. `seen` gets the names
 * of those that were in view. With another `of` there are other ends.
 */
export function useSeen<T extends HTMLElement>(
  of: unknown,
  seen: (ends: string[]) => void,
): RefObject<T | null> {
  const box = useRef<T>(null);
  const tell = useRef(seen);
  tell.current = seen;
  // biome-ignore lint/correctness/useExhaustiveDependencies: it has other ends then.
  useEffect(() => {
    const ends = [
      ...(box.current?.querySelectorAll<HTMLElement>(UNREAD) ?? []),
    ];
    return whenSeen(ends, (all) =>
      tell.current(all.map(({ dataset }) => dataset.end ?? "")),
    );
  }, [of]);
  return box;
}

/**
 * Says which of these were in view, above the bar, in a window that somebody can
 * see. Each is told once. What comes back stops it.
 */
export function whenSeen(
  ends: readonly HTMLElement[],
  seen: (ends: HTMLElement[]) => void,
): (() => void) | undefined {
  const page = ends[0]?.closest(".plan");
  const bar = page?.querySelector(".handoff-bar");
  if (!page || !bar) return undefined;
  const left = new Set(ends);
  let view: IntersectionObserver | undefined;
  // The bar can be higher with other words. This also says how high it is to begin
  // with.
  const size = new ResizeObserver(() => {
    view?.disconnect();
    view = new IntersectionObserver(
      (entries, it) => {
        const now = entries
          .filter(({ isIntersecting }) => isIntersecting)
          .map(({ target }) => target as HTMLElement);
        for (const end of now) {
          it.unobserve(end);
          left.delete(end);
        }
        if (now.length > 0) seen(now);
      },
      { root: page, rootMargin: `0px 0px -${bar.clientHeight}px 0px` },
    );
    for (const end of left) view.observe(end);
  });
  size.observe(bar);
  return () => {
    view?.disconnect();
    size.disconnect();
  };
}

/**
 * What does something of its own with Space, or takes it as a letter. Nothing here
 * asks for a role: the panel of the tab has one, and all of the page is in that.
 */
const TAKES_SPACE =
  "a[href], button, input, select, summary, textarea, [contenteditable]";

/**
 * Space does the same as "Read on", for as long as that button is there: it is the
 * key that moves on in everything that is long. Whatever has the keyboard comes
 * first, so it never presses anything and is never missing in a text. The browser
 * would go on by more than there is above the bar, and past the end of a task.
 */
export function readOnWithSpace(button: HTMLElement): () => void {
  const page = button.closest(".plan");
  const listen = (event: KeyboardEvent) => {
    const { key, target } = event;
    if (key !== " " || event.defaultPrevented) return;
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey)
      return;
    const at = target instanceof HTMLElement ? target : document.body;
    // Another pane has the keyboard, or one of the controls. After a click into the
    // text it is with what is around the page.
    if (!page || !(at.contains(page) || page.contains(at))) return;
    if (at.closest(TAKES_SPACE)) return;
    // The tab is behind another one.
    if (!button.checkVisibility()) return;
    event.preventDefault();
    readOn(button);
  };
  document.addEventListener("keydown", listen);
  return () => document.removeEventListener("keydown", listen);
}

/** So much of what somebody has just read stays in view. */
const STAYS = 48;

/** "Read on": the next part of the page that was not in view. */
export function readOn(button: HTMLElement): void {
  const page = button.closest(".plan");
  const bar = button.closest(".handoff-bar");
  const next = page?.querySelector(UNREAD);
  if (!page || !bar || !next) return;
  const room = page.clientHeight - bar.clientHeight;
  const at =
    next.getBoundingClientRect().bottom - page.getBoundingClientRect().top;
  // It is above for whoever went to the end in one go. They get to see it with
  // what is around it. Otherwise it stays in view until it is told as seen, however
  // fast somebody presses: what has gone by unseen would have to come back.
  const step = Math.max(room - STAYS, STAYS);
  const top = at < 0 ? at - room / 2 : Math.min(step, Math.max(at - STAYS, 0));
  page.scrollBy({ top });
}
