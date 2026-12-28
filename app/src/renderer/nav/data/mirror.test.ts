import type { Event } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";
import { type Kind, Mirror } from "./mirror.ts";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** An engine with things that are a word each, and a log of their changes. */
class Engine {
  seq = 10;
  readonly words = new Map<string, string>();
  readonly asked: string[] = [];
  /** Set to hold answers back until `release`. They are as old as the question. */
  held: (() => void)[] | undefined;
  down = false;
  /** This one cannot be read. */
  broken: string | undefined;
  followers: { since: number; handler: (message: Delivery) => void }[] = [];

  async #answer<T>(question: string, read: () => T): Promise<T> {
    this.asked.push(question);
    if (this.down) throw new Error("not connected");
    if (this.broken === question) throw new Error("internal");
    const answer = read();
    const { held } = this;
    if (held) await new Promise<void>((resolve) => held.push(resolve));
    return answer;
  }

  readonly kind: Kind<string> = {
    all: () =>
      this.#answer("all", () => ({ seq: this.seq, items: [...this.words] })),
    one: (id) =>
      this.#answer(id, () => ({ seq: this.seq, value: this.words.get(id) })),
    about: (event) =>
      event.entity_type === "word" ? event.entity_id : undefined,
  };

  readonly follow = (
    since: number,
    handler: (message: Delivery) => void,
  ): (() => void) => {
    this.followers.push({ since, handler });
    return () => {};
  };

  /** Change a word, as any client can. */
  write(id: string, word: string | undefined): { seq: number; value: string } {
    if (word === undefined) this.words.delete(id);
    else this.words.set(id, word);
    return { seq: ++this.seq, value: word ?? "" };
  }

  tell(id: string, seq = this.seq, entity_type = "word"): void {
    const event: Event = {
      seq,
      ts: 0,
      actor: "user",
      kind: "word.changed",
      entity_type,
      entity_id: id,
      data: {},
    };
    this.push({ push: "event", ...event });
  }

  push(message: Delivery): void {
    this.followers.at(-1)?.handler(message);
  }

  release(): void {
    const { held } = this;
    this.held = undefined;
    for (const answer of held ?? []) answer();
  }
}

let engine: Engine;
let mirror: Mirror<{ words: Kind<string> }>;
beforeEach(() => {
  engine = new Engine();
  engine.words.set("a", "apple").set("b", "bread");
  mirror = new Mirror({ words: engine.kind }, engine.follow);
});

/** Let everything that is answered arrive, without any time going by. */
const settle = () => vi.advanceTimersByTimeAsync(0);
const words = () => Object.fromEntries(mirror.state().things.words);

async function loaded(): Promise<void> {
  mirror.connected();
  await settle();
  expect(mirror.state().phase).toBe("ready");
  engine.asked.length = 0;
}

test("it loads everything and follows the log from there", async () => {
  expect(mirror.state().phase).toBe("loading");
  mirror.connected();
  await settle();
  expect(mirror.state().phase).toBe("ready");
  expect(words()).toEqual({ a: "apple", b: "bread" });
  expect(engine.followers.map(({ since }) => since)).toEqual([10]);
});

test("it follows from the oldest of several answers", async () => {
  const late: Kind<string> = {
    ...engine.kind,
    all: async () => ({ seq: 7, items: [] }),
  };
  const both = new Mirror({ words: engine.kind, late }, engine.follow);
  both.connected();
  await settle();
  expect(engine.followers.map(({ since }) => since)).toEqual([7]);
});

test("an event makes it ask for that one thing again", async () => {
  await loaded();
  engine.write("a", "apricot");
  engine.tell("a");
  engine.write("c", "corn");
  engine.tell("c");
  engine.write("b", undefined);
  engine.tell("b");
  engine.tell("x", engine.seq, "other");
  await settle();
  expect(engine.asked).toEqual(["a", "c", "b"]);
  expect(words()).toEqual({ a: "apricot", c: "corn" });
});

test("things are in the order they were made in, whichever is answered first", async () => {
  await loaded();
  const answers: (() => void)[] = [];
  engine.held = answers;
  for (const id of ["c", "d"]) {
    engine.write(id, id);
    engine.tell(id);
  }
  answers[1]?.();
  await settle();
  expect(Object.keys(words())).toEqual(["a", "b", "d"]);
  answers[0]?.();
  await settle();
  expect(Object.keys(words())).toEqual(["a", "b", "c", "d"]);
  // Nothing that is there already moves when it changes.
  mirror.put("words", "a", engine.write("a", "apricot"));
  expect(Object.keys(words())).toEqual(["a", "b", "c", "d"]);
});

test("what changes while it is asked for is asked for once more", async () => {
  await loaded();
  engine.held = [];
  for (const word of ["1", "2", "3"]) {
    engine.write("a", word);
    engine.tell("a");
  }
  expect(engine.asked).toEqual(["a"]);
  engine.release();
  await settle();
  expect(engine.asked).toEqual(["a", "a"]);
  expect(words().a).toBe("3");
});

test("an answer never replaces a newer one", async () => {
  await loaded();
  engine.held = [];
  engine.tell("a");
  mirror.put("words", "a", engine.write("a", "apricot"));
  engine.release();
  await settle();
  expect(words().a).toBe("apricot");
});

test("it asks for a few things at a time", async () => {
  await loaded();
  engine.held = [];
  for (let i = 0; i < 100; i++) engine.tell(`w${i}`);
  expect(engine.asked.length).toBe(16);
  engine.release();
  await settle();
  expect(engine.asked.length).toBe(100);
});

test("resync_required: everything is loaded again, and shown until then", async () => {
  await loaded();
  engine.held = [];
  engine.write("a", "apricot");
  engine.push({ push: "resync_required" });
  await settle();
  expect(mirror.state().phase).toBe("ready");
  expect(words().a).toBe("apple");
  engine.release();
  await settle();
  expect(words().a).toBe("apricot");
  expect(engine.followers.map(({ since }) => since)).toEqual([10, 11]);
  engine.write("a", "avocado");
  engine.tell("a");
  await settle();
  expect(words().a).toBe("avocado");
});

test("resync_required: what was answered meanwhile is not lost", async () => {
  await loaded();
  engine.held = [];
  engine.push({ push: "resync_required" });
  mirror.put("words", "n", engine.write("n", "new"));
  engine.release();
  await settle();
  expect(words().n).toBe("new");
});

test("resync_required: after a power cut the numbers start from an earlier one", async () => {
  await loaded();
  mirror.put("words", "a", { seq: 20, value: "lost" });
  mirror.put("words", "x", { seq: 21, value: "lost too" });
  // The engine's database is as it was at event 10.
  engine.push({ push: "resync_required" });
  await settle();
  expect(words()).toEqual({ a: "apple", b: "bread" });
  expect(engine.followers.at(-1)?.since).toBe(10);
  engine.write("a", "apricot");
  engine.tell("a");
  await settle();
  expect(words().a).toBe("apricot");
});

test("a reconnect needs nothing: the events that were missed still come", async () => {
  await loaded();
  mirror.connected();
  await settle();
  expect(engine.asked).toEqual([]);
  expect(engine.followers).toHaveLength(1);
});

test("without a connection it says so, and goes on as soon as there is one", async () => {
  engine.down = true;
  mirror.connected();
  await settle();
  expect(mirror.state().phase).toBe("trying");
  engine.down = false;
  mirror.connected();
  await settle();
  expect(mirror.state().phase).toBe("ready");
});

test("what fails is tried again, with longer and longer pauses", async () => {
  engine.down = true;
  mirror.connected();
  await vi.advanceTimersByTimeAsync(60_000);
  // 0, 0.25, 0.75, 1.75, 3.75, 7.75 and then every 5 seconds.
  expect(engine.asked.length).toBe(16);
  engine.down = false;
  await vi.advanceTimersByTimeAsync(5_000);
  expect(words()).toEqual({ a: "apple", b: "bread" });

  engine.down = true;
  engine.write("a", "apricot");
  engine.tell("a");
  await settle();
  // Old, but still there.
  expect(mirror.state().phase).toBe("ready");
  expect(words().a).toBe("apple");
  engine.down = false;
  await vi.advanceTimersByTimeAsync(250);
  expect(words().a).toBe("apricot");
});

test("one thing that cannot be read does not hold up the others", async () => {
  await loaded();
  engine.broken = "a";
  engine.tell("a");
  await settle();
  engine.write("b", "bun");
  engine.tell("b");
  await settle();
  expect(words()).toEqual({ a: "apple", b: "bun" });
  engine.broken = undefined;
  engine.write("a", "apricot");
  await vi.advanceTimersByTimeAsync(5_000);
  expect(words().a).toBe("apricot");
});

/** A change that the test ends. */
function change(id: string, word: string) {
  const answer = Promise.withResolvers<{ seq: number; value: string }>();
  let sent = false;
  const done = mirror.change(
    "words",
    id,
    () => word,
    () => {
      sent = true;
      return answer.promise;
    },
  );
  return { answer, done, sent: () => sent };
}

test("a change shows at once, and then what the engine made of it", async () => {
  await loaded();
  const { answer, done } = change("a", " apricot ");
  expect(words().a).toBe(" apricot ");
  answer.resolve(engine.write("a", "apricot"));
  await done;
  expect(words().a).toBe("apricot");
});

test("a change that fails is taken back, and nothing else with it", async () => {
  await loaded();
  const { answer, done } = change("a", "apricot");
  engine.write("a", "avocado");
  engine.tell("a");
  await settle();
  expect(words().a).toBe("apricot");
  answer.reject(new Error("no"));
  await expect(done).rejects.toThrow("no");
  expect(words().a).toBe("avocado");
});

test("changes of one thing wait for each other, and the last one counts", async () => {
  await loaded();
  const first = change("a", "1");
  const second = change("a", "2");
  const other = change("b", "3");
  await settle();
  expect(words()).toEqual({ a: "2", b: "3" });
  expect([first.sent(), second.sent(), other.sent()]).toEqual([
    true,
    false,
    true,
  ]);
  first.answer.reject(new Error("no"));
  await expect(first.done).rejects.toThrow("no");
  await settle();
  expect(words().a).toBe("2");
  expect(second.sent()).toBe(true);
  second.answer.resolve(engine.write("a", "2"));
  await second.done;
  expect(words().a).toBe("2");
  other.answer.resolve(engine.write("b", "3"));
  await other.done;
});

test("a change whose turn has come sees what the one before it made", async () => {
  await loaded();
  const add = (letter: string) =>
    mirror.change(
      "words",
      "a",
      (now) => now,
      async () => engine.write("a", `${words().a}${letter}`),
    );
  await Promise.all([add("1"), add("2"), add("3")]);
  expect(words().a).toBe("apple123");
});

test("what has to come after a change can wait for it", async () => {
  await loaded();
  await mirror.settled("words", "a");
  const { answer, done } = change("a", "1");
  const second = change("a", "2");
  let settled = false;
  const waiting = mirror.settled("words", "a").then(() => {
    settled = true;
  });
  answer.resolve(engine.write("a", "1"));
  await done;
  await settle();
  expect(settled).toBe(false);
  second.answer.reject(new Error("no"));
  await expect(second.done).rejects.toThrow("no");
  await waiting;
  expect(settled).toBe(true);
});

test("what is about all of a kind waits for the changes of each of them", async () => {
  await loaded();
  await mirror.settledAll("words");
  const first = change("a", "1");
  const second = change("b", "2");
  const said: string[] = [];
  const waiting = mirror.settledAll("words").then(() => said.push("words"));
  first.answer.resolve(engine.write("a", "1"));
  await first.done;
  await settle();
  expect(said).toEqual([]);
  second.answer.reject(new Error("no"));
  await expect(second.done).rejects.toThrow("no");
  await waiting;
  expect(said).toEqual(["words"]);
});

test("whoever watches is told of each change, until they leave", async () => {
  let told = 0;
  const leave = mirror.watch(() => told++);
  await loaded();
  expect(told).toBe(1);
  mirror.put("words", "c", engine.write("c", "corn"));
  expect(told).toBe(2);
  leave();
  mirror.put("words", "c", engine.write("c", "cake"));
  expect(told).toBe(2);
});
