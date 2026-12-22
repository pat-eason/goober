// What of the list is on the screen. The user reads it and is about to press
// something in it, so nothing may move there by itself: what comes in while they
// look is a number, and what ends stays where it is and says so. The list is as
// it is in the engine again as soon as they do something with it, or look away.

import type { Inbox, InboxItem } from "@goober/protocol";

export interface DrawnItem {
  item: InboxItem;
  /** It doesn't wait any more. Somebody else answered it, or it ended. */
  isOver: boolean;
}

export interface Drawn {
  items: readonly DrawnItem[];
  /** Those that wait and are not among them, in their order. */
  more: readonly string[];
}

/** The items that were there `then`, as they are `now`. */
export function drawnOf(then: Inbox, now: Inbox): Drawn {
  const waiting = new Map(now.items.map((item) => [item.id, item]));
  const items = then.items.map((item) => ({
    item: waiting.get(item.id) ?? item,
    isOver: !waiting.has(item.id),
  }));
  const there = new Set(then.items.map(({ id }) => id));
  const more = now.items.map(({ id }) => id).filter((id) => !there.has(id));
  return { items, more };
}

/**
 * The same list with each item as it was last. One that changes on the screen and
 * ends after that is read as the user had it in front of them, and not as it was
 * when they came. It is `then` itself when nothing has changed.
 */
export function followed(then: Inbox, now: Inbox): Inbox {
  const waiting = new Map(now.items.map((item) => [item.id, item]));
  const items = then.items.map((item) => waiting.get(item.id) ?? item);
  const isSame = items.every((item, at) => item === then.items[at]);
  return isSame ? then : { ...then, items };
}

/** Which one is next after this one, in the engine's order and around the end. */
export function nextAfter(
  id: string,
  then: Inbox,
  now: Inbox,
): string | undefined {
  const waiting = new Set(now.items.map((item) => item.id));
  const at = then.items.findIndex((item) => item.id === id);
  const after = then.items.slice(at + 1).find((item) => waiting.has(item.id));
  return (after ?? now.items.find((item) => item.id !== id))?.id;
}
