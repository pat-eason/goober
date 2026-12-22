import type { Inbox, InboxItem } from "@goober/protocol";
import { expect, test } from "vitest";
import { drawnOf, followed, nextAfter } from "./drawn.ts";

const item = (id: string, version = "1") => ({ id, version }) as InboxItem;
const inbox = (...items: InboxItem[]): Inbox => ({
  count: { open: items.length, stopped: 0, later: 0 },
  items,
  later: [],
});
const [a, b, c] = [item("a"), item("b"), item("c")];
const lines = (then: Inbox, now: Inbox) =>
  drawnOf(then, now).items.map(({ item, isOver }) => [
    item.id,
    item.version,
    isOver,
  ]);

test("what comes in is a number, and nothing that is there moves for it", () => {
  const drawn = drawnOf(inbox(b), inbox(a, b, c));
  expect(drawn.items).toEqual([{ item: b, isOver: false }]);
  expect(drawn.more).toEqual(["a", "c"]);
});

test("what is over keeps its place, as it was last", () => {
  expect(lines(inbox(a, b, c), inbox(a, c))).toEqual([
    ["a", "1", false],
    ["b", "1", true],
    ["c", "1", false],
  ]);
  expect(lines(inbox(a), inbox())).toEqual([["a", "1", true]]);
});

test("what has changed is there as it is now", () => {
  expect(lines(inbox(a, b), inbox(item("b", "2"), a))).toEqual([
    ["a", "1", false],
    ["b", "2", false],
  ]);
});

test("what has changed and is over then is there as it was last", () => {
  const then = inbox(a, b);
  const changed = followed(then, inbox(c, item("b", "2"), a));
  // Nothing comes in with it, and nothing moves.
  expect(changed.items.map(({ id }) => id)).toEqual(["a", "b"]);
  expect(lines(changed, inbox(a))).toEqual([
    ["a", "1", false],
    ["b", "2", true],
  ]);
  // The very same list, so that the page isn't drawn again for nothing.
  expect(followed(then, inbox(b, a, c))).toBe(then);
  expect(followed(then, inbox())).toBe(then);
});

test("next is the one below that still waits, and after the last the first", () => {
  const then = inbox(a, b, c);
  expect(nextAfter("a", then, inbox(b, c))).toBe("b");
  // Somebody else has answered the one below.
  expect(nextAfter("a", then, inbox(c))).toBe("c");
  expect(nextAfter("c", then, inbox(a, b))).toBe("a");
  // One that came in since is the only one that is left.
  expect(nextAfter("c", then, inbox(item("new")))).toBe("new");
  expect(nextAfter("a", inbox(a), inbox())).toBeUndefined();
});

test("next is never the one that was just answered", () => {
  // An answer that didn't end it, such as another try with the same limit.
  expect(nextAfter("a", inbox(a), inbox(a))).toBeUndefined();
  expect(nextAfter("a", inbox(a, b), inbox(a, b))).toBe("b");
});
