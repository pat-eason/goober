// How the names of the parts fit beside each other. That depends on the width of the
// drawer, the size and the font of the text, the space around things and the number
// behind a name. So it is measured.

import { type RefObject, useLayoutEffect } from "react";

/**
 * The first one that has room for all of it. The last one always does: only the part
 * that is open has its name there, and the others say theirs when they are pointed at.
 */
const WAYS = ["wide", "close", "names", "icons"] as const;

/** A name can give way instead of the row, and then it is cut. */
const isCut = (row: HTMLElement): boolean =>
  row.scrollWidth > row.clientWidth ||
  [...row.querySelectorAll(".drawer-tab-name")].some(
    (name) => name.scrollWidth > name.clientWidth,
  );

/** Says on the row which one that is. The row can come later. */
export function useFit(
  row: RefObject<HTMLElement | null>,
  isThere: boolean,
): void {
  useLayoutEffect(() => {
    const it = row.current;
    if (it === null || !isThere) return;
    const read = () => {
      // Nothing is drawn in between.
      for (const way of WAYS) {
        it.dataset.fit = way;
        if (!isCut(it)) return;
      }
    };
    read();
    const sizes = new ResizeObserver(read);
    for (const each of [it, ...it.children]) sizes.observe(each);
    return () => sizes.disconnect();
  }, [row, isThere]);
}
