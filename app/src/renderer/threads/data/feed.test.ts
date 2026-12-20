import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";
import type { Kind } from "../../nav/data/mirror.ts";
import { Feed } from "./feed.ts";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());
const settle = () => vi.advanceTimersByTimeAsync(0);

/** An engine with words. Its lists can be held back, as old as they are. */
class Engine {
  seq = 10;
  readonly words = new Map([["a", "one"]]);
  lists = 0;
  held: (() => void)[] | undefined;

  readonly kinds = {
    words: {
      all: async () => {
        this.lists++;
        const answer = { seq: this.seq, items: [...this.words] };
        const { held } = this;
        if (held) await new Promise<void>((resolve) => held.push(resolve));
        return answer;
      },
      one: async (id) => ({ seq: this.seq, value: this.words.get(id) }),
      about: ({ entity_id }) => entity_id,
    } satisfies Kind<string>,
  };

  /** Change a word, and give what the log says about it. */
  write(id: string, word: string): Delivery {
    this.words.set(id, word);
    return {
      push: "event",
      seq: ++this.seq,
      ts: 0,
      actor: "user",
      kind: "word.changed",
      entity_type: "word",
      entity_id: id,
      data: {},
    };
  }
}

const wordsIn = (feed: Feed<Engine["kinds"]>) =>
  Object.fromEntries(feed.mirror.state().things.words);

test("it waits for the subscription, and then hears everything", async () => {
  const engine = new Engine();
  const feed = new Feed(engine.kinds, false);
  await settle();
  expect(engine.lists).toBe(0);
  feed.receive({ push: "subscribed", seq: 0 });
  await settle();
  expect(wordsIn(feed)).toEqual({ a: "one" });
  feed.receive(engine.write("b", "two"));
  await settle();
  expect(wordsIn(feed)).toEqual({ a: "one", b: "two" });
  expect(engine.lists).toBe(1);
});

test("what happens while the list is on its way is not missed", async () => {
  const engine = new Engine();
  engine.held = [];
  const feed = new Feed(engine.kinds, true);
  await settle();
  feed.receive(engine.write("b", "two"));
  for (const answer of engine.held) answer();
  engine.held = undefined;
  await settle();
  expect(wordsIn(feed)).toEqual({ a: "one", b: "two" });
});

test("after a gap it loads again, and never before the events are back", async () => {
  const engine = new Engine();
  const feed = new Feed(engine.kinds, true);
  await settle();
  feed.receive({ push: "resync_required" });
  // Nobody tells about this one.
  engine.write("b", "two");
  await settle();
  expect(engine.lists).toBe(1);
  feed.receive({ push: "subscribed", seq: 0 });
  await settle();
  expect(engine.lists).toBe(2);
  expect(wordsIn(feed)).toEqual({ a: "one", b: "two" });
});

test("a gap while the first list is on its way is made up for", async () => {
  const engine = new Engine();
  engine.held = [];
  const feed = new Feed(engine.kinds, true);
  await settle();
  const { held } = engine;
  engine.held = undefined;
  // The list was made before this, and the event is lost in the gap.
  engine.write("b", "two");
  feed.receive({ push: "resync_required" });
  feed.receive({ push: "subscribed", seq: 0 });
  for (const answer of held) answer();
  await settle();
  expect(wordsIn(feed)).toEqual({ a: "one", b: "two" });
});
