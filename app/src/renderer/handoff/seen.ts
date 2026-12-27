// What was on the screen, and the way to what was not. The bar is over the end of
// the page, so nothing behind it counts.

/** At the end of something that has to be read, for as long as it was not. */
const UNREAD = "[data-unread]";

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
  // what is around it.
  const top = at < 0 ? at - room / 2 : Math.max(room - STAYS, STAYS);
  page.scrollBy({ top });
}
