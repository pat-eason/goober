import type {
  Burst,
  Event,
  Message,
  MessagePage,
  Versioned,
} from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  CHUNK,
  Conversation,
  lineOf,
  newSince,
  type Source,
} from "./conversation.ts";

/** An engine with one line of talk. Its answers come when they are let go. */
class FakeEngine implements Source {
  seq = 0;
  all: Message[] = [];
  bursts = new Map<string, Burst>();
  asked: string[] = [];
  fails = false;
  #held: (() => void)[] | undefined;

  hold(): void {
    this.#held = [];
  }
  async release(): Promise<void> {
    const held = this.#held ?? [];
    this.#held = undefined;
    for (const answer of held) answer();
    await settle();
  }
  async #answer<T>(what: string, value: () => T): Promise<T> {
    this.asked.push(what);
    if (this.fails) throw new Error("not now");
    // As it is when it was asked, and not when the answer arrives.
    const answer = structuredClone(value());
    const held = this.#held;
    if (held) await new Promise<void>((resolve) => held.push(resolve));
    return answer;
  }

  say(id: string, change: Partial<Message> = {}): Message {
    this.seq++;
    const message: Message = {
      id,
      session_id: "s",
      thread_id: null,
      burst_id: null,
      kind: "chat",
      author: "user",
      agent_id: null,
      body: { text: id },
      state: "complete",
      note: null,
      end: null,
      short_reason: null,
      context: null,
      cost: null,
      via_assistant: false,
      created_at: this.seq,
      place: this.seq,
      merge: null,
      decision: null,
      ...change,
    };
    this.all.push(message);
    return message;
  }
  change(id: string, change: Partial<Message>): void {
    this.seq++;
    this.all = this.all.map((each) =>
      each.id === id ? { ...each, ...change } : each,
    );
  }

  list = ({ before = Infinity, limit = 200 }) =>
    this.#answer(`list ${before}`, (): MessagePage => {
      const placed = this.all
        .filter(({ place }) => place !== null && place < before)
        .sort((a, b) => (a.place ?? 0) - (b.place ?? 0));
      const messages = placed.slice(-limit);
      return {
        seq: this.seq,
        messages,
        earlier:
          placed.length > messages.length ? (messages[0]?.place ?? null) : null,
        waiting:
          before === Infinity
            ? this.all.filter(
                ({ place, body }) => place === null && body !== "purged",
              )
            : [],
        burst:
          [...this.bursts.values()].find(({ state }) => state === "running") ??
          null,
      };
    });
  message = (id: string) =>
    this.#answer(`message ${id}`, (): Versioned<Message> => {
      const value = this.all.find((each) => each.id === id);
      if (!value) throw new Error("gone");
      return { seq: this.seq, value };
    });
  burst = (id: string) =>
    this.#answer(`burst ${id}`, () => ({
      seq: this.seq,
      value: this.bursts.get(id) as Burst,
    }));
  isGone = (error: unknown) => (error as Error).message === "no such line";
}

const settle = () => vi.advanceTimersByTimeAsync(0);
let engine: FakeEngine;
let talk: Conversation;

beforeEach(() => {
  vi.useFakeTimers();
  engine = new FakeEngine();
  talk = new Conversation({ session: "s" }, engine);
});
afterEach(() => {
  talk.close();
  vi.useRealTimers();
});

const event = (
  entity_type: string,
  entity_id: string,
  kind = `${entity_type}.changed`,
  data = {},
): Event => ({
  seq: engine.seq,
  ts: 0,
  actor: "system",
  kind,
  entity_type,
  entity_id,
  data,
});
const ids = () => talk.shown().chunks.flatMap((chunk) => chunk.ids);
const text = (id: string) => {
  const body = talk.message(id)?.blocks;
  return body
    ?.map((block) => ("inside" in block ? block.inside.join("") : ""))
    .join("\n");
};
const piece = (message_id: string, at: number, text: string) =>
  talk.piece({
    session_id: "s",
    thread_id: null,
    message_id,
    round: 0,
    at,
    text,
  });
const streaming = (id: string, text: string | null = "") =>
  engine.say(id, {
    author: "agent",
    agent_id: "a",
    state: "streaming",
    body: text === null ? null : { text },
  });

test("the end first, and what is before it when it is asked for", async () => {
  for (let i = 1; i <= 130; i++) engine.say(`m${i}`);
  await talk.load();
  expect(ids()).toHaveLength(60);
  expect(ids().at(-1)).toBe("m130");
  expect(talk.shown()).toMatchObject({ phase: "ready", more: true });
  const before = talk.shown().chunks;
  await talk.loadEarlier();
  await talk.loadEarlier();
  expect(ids()).toEqual(engine.all.map(({ id }) => id));
  expect(talk.shown().more).toBe(false);
  // What was there is the same, so nothing of it is drawn again.
  expect(talk.shown().chunks.slice(-before.length)).toEqual(before);
  for (const chunk of before) expect(talk.shown().chunks).toContain(chunk);
  for (const { ids } of talk.shown().chunks)
    expect(ids.length).toBeLessThanOrEqual(CHUNK);
});

test("when the message before was written, also when that isn't here yet", async () => {
  for (let i = 1; i <= 100; i++) engine.say(`m${i}`);
  await talk.load();
  const [first = ""] = ids();
  expect(talk.shown().more).toBe(true);
  expect(talk.before(first)).toBeNull();
  expect(talk.before("m100")?.id).toBe("m99");
  await talk.loadEarlier();
  expect(talk.shown().more).toBe(false);
  expect(talk.before("m1")).toBeUndefined();
  expect(talk.before(first)?.id).toBe(`m${Number(first.slice(1)) - 1}`);
});

test("what is said in a thread stays out of the main line", async () => {
  engine.say("m");
  await talk.load();
  // The events do not say that it is in a thread.
  engine.say("t", { thread_id: "t" });
  engine.bursts.set("b", {
    id: "b",
    session_id: "s",
    thread_id: "t",
    message_id: "t",
    state: "running",
    hops: 0,
    question: null,
    waits_for_place: null,
  });
  talk.receive(event("burst", "b", "burst.started", { message_id: "t" }));
  await settle();
  expect(ids()).toEqual(["m"]);
  expect(talk.shown().burst).toBeUndefined();
  // What a call costs is no reason to ask for the message.
  engine.asked.length = 0;
  talk.receive(event("usage_event", "c", "call.started", { message_id: "t" }));
  await settle();
  expect(engine.asked).toEqual([]);
  // What came out of a thread is part of it, with the event of the thread.
  engine.say("out", { kind: "merge" });
  talk.receive(event("thread", "t", "thread.merged", { message_id: "out" }));
  await settle();
  expect(ids()).toEqual(["m", "out"]);
});

test("an event is about its line, and a thread that ends about where it went", () => {
  expect(lineOf({ session_id: "s", thread_id: null })).toEqual({
    session: "s",
  });
  expect(lineOf({ session_id: "s", thread_id: "t" })).toEqual({
    session: "s",
    thread: "t",
  });
  const ended = { session_id: "s", into_session_id: "s", into_thread_id: "up" };
  expect(lineOf(ended)).toEqual({ session: "s", thread: "up" });
  expect(
    lineOf({ ...ended, into_session_id: "new", into_thread_id: null }),
  ).toEqual({ session: "new" });
  expect(lineOf({ outcome: "discarded" })).toBeUndefined();
});

test("a thread asks for its own messages", async () => {
  const list = vi.fn(engine.list);
  const thread = new Conversation(
    { session: "s", thread: "t" },
    {
      list,
      message: engine.message,
      burst: engine.burst,
      isGone: engine.isGone,
    },
  );
  for (let i = 1; i <= 70; i++) engine.say(`m${i}`);
  await thread.load();
  await thread.loadEarlier();
  expect(list.mock.calls.map(([params]) => params)).toEqual([
    { session_id: "s", thread_id: "t", limit: 60 },
    { session_id: "s", thread_id: "t", limit: 60, before: 11 },
  ]);
  thread.close();
});

test("it loads as far up as a message is", async () => {
  for (let i = 1; i <= 700; i++) engine.say(`m${i}`);
  // Asked for before the end is there.
  const reached = talk.reach(130);
  void talk.load();
  expect(await reached).toBe(true);
  expect(ids()).toContain("m130");
  expect(ids()).not.toContain("m20");
  // In large steps, and only as many as it takes.
  expect(engine.asked).toEqual([
    "list Infinity",
    "list 641",
    "list 441",
    "list 241",
  ]);
  expect(await talk.reach(700)).toBe(true);
  expect(engine.asked).toHaveLength(4);
  engine.fails = true;
  expect(await talk.reach(1)).toBe(false);
  engine.fails = false;
  expect(await talk.reach(1)).toBe(true);
  // Before everything there is nothing.
  expect(await talk.reach(0)).toBe(false);
});

test("draft_survives: a line that was let go comes back where the reader was", async () => {
  for (let i = 1; i <= 400; i++) engine.say(`m${i}`);
  const again = new Conversation({ session: "s" }, engine, {
    id: "m200",
    place: 200,
    offset: -12,
  });
  const shown: (string | undefined)[] = [];
  again.watch(() => shown.push(again.shown().chunks[0]?.ids[0]));
  await again.load();
  const first = again.shown().chunks[0]?.ids[0];
  expect(again.shown().chunks.flatMap(({ ids }) => ids)).toContain("m200");
  expect(again.position?.id).toBe("m200");
  // It is there at once. The end alone was never shown.
  expect(new Set(shown.filter((id) => id !== undefined))).toEqual(
    new Set([first]),
  );
  again.close();
});

test("a part that could not be had can be asked for again", async () => {
  for (let i = 1; i <= 70; i++) engine.say(`m${i}`);
  await talk.load();
  engine.fails = true;
  await talk.loadEarlier();
  expect(talk.shown()).toMatchObject({ earlier: "failed", more: true });
  engine.fails = false;
  await talk.loadEarlier();
  expect(talk.shown()).toMatchObject({ earlier: "idle", more: false });
});

test("pieces go to the end of the reply, and only that message changes", async () => {
  engine.say("question");
  streaming("reply");
  await talk.load();
  const line = vi.fn();
  const reply = vi.fn();
  const question = vi.fn();
  talk.watch(line);
  talk.watchMessage("reply", reply);
  talk.watchMessage("question", question);
  const words = "one two three four five".split(/(?<= )/);
  let at = 0;
  for (const word of words) {
    piece("reply", at, word);
    at += word.length;
  }
  expect(reply).not.toHaveBeenCalled();
  vi.advanceTimersByTime(100);
  expect(text("reply")).toBe("one two three four five");
  // All of them at once, and nobody else was told.
  expect(reply).toHaveBeenCalledTimes(1);
  expect(question).not.toHaveBeenCalled();
  expect(line).not.toHaveBeenCalled();
});

test("a piece that is there already is not added again, and one that is missing is asked for", async () => {
  streaming("reply", "one two ");
  await talk.load();
  piece("reply", 0, "one ");
  piece("reply", 4, "two ");
  piece("reply", 8, "three ");
  vi.advanceTimersByTime(100);
  expect(text("reply")).toBe("one two three");
  engine.change("reply", { body: { text: "one two three four five six" } });
  piece("reply", 24, "six");
  await settle();
  expect(engine.asked.at(-1)).toBe("message reply");
  expect(text("reply")).toBe("one two three four five six");
});

test("pieces that come before their message wait for it", async () => {
  await talk.load();
  engine.hold();
  streaming("reply");
  talk.receive(event("message", "reply", "turn.started"));
  piece("reply", 0, "one ");
  piece("reply", 4, "two");
  await engine.release();
  expect(text("reply")).toBe("one two");
});

test("an answer that is older than the pieces takes nothing away", async () => {
  streaming("reply");
  await talk.load();
  engine.hold();
  engine.seq++;
  talk.receive(event("message", "reply"));
  piece("reply", 0, "one two");
  await engine.release();
  expect(text("reply")).toBe("one two");
});

test("streaming: what was drawn stays when the reply ends", async () => {
  streaming("reply");
  await talk.load();
  expect(talk.message("reply")?.blocks).toEqual([]);
  piece("reply", 0, "First.\n\nSec");
  piece("reply", 11, "ond.\n\n");
  vi.advanceTimersByTime(100);
  const before = talk.message("reply")?.blocks;
  engine.change("reply", {
    state: "complete",
    body: { text: "First.\n\nSecond.\n\nAnd more that came at once." },
  });
  talk.receive(event("message", "reply", "message.completed"));
  await settle();
  const after = talk.message("reply")?.blocks;
  expect(after).toHaveLength(3);
  expect(after?.[0]).toBe(before?.[0]);
  expect(talk.message("reply")?.message.state).toBe("complete");
  // A piece that comes late is none any more.
  piece("reply", 50, "late");
  vi.advanceTimersByTime(100);
  expect(talk.message("reply")?.blocks).toBe(after);
});

test("an old answer never replaces a newer one", async () => {
  engine.say("a");
  await talk.load();
  engine.hold();
  engine.seq++;
  talk.receive(event("message", "a"));
  const old = engine.release;
  engine.seq += 5;
  talk.put({
    seq: engine.seq,
    value: { ...(engine.all[0] as Message), body: "purged" },
  });
  await old.call(engine);
  expect(talk.message("a")?.message.body).toBe("purged");
});

test("a message waits, has its turn, and is in the line", async () => {
  await talk.load();
  engine.say("first", { state: "queued", place: null });
  talk.receive(event("message", "first", "message.queued"));
  engine.say("second", { state: "queued", place: null });
  talk.receive(event("message", "second", "message.queued"));
  await settle();
  const waiting = () => talk.shown().waiting.map(({ id }) => id);
  expect(waiting()).toEqual(["first", "second"]);
  expect(ids()).toEqual([]);

  const burst: Burst = {
    id: "b",
    session_id: "s",
    thread_id: null,
    message_id: "first",
    state: "running",
    hops: 0,
    question: null,
    waits_for_place: null,
  };
  engine.bursts.set("b", burst);
  engine.change("first", { state: "complete", place: 100, burst_id: "b" });
  talk.receive(event("burst", "b", "burst.started", { message_id: "first" }));
  await settle();
  expect(waiting()).toEqual(["second"]);
  expect(ids()).toEqual(["first"]);
  expect(talk.shown().burst).toMatchObject({ id: "b", state: "running" });

  // One that is taken back while it waits is in neither list.
  engine.change("second", { body: "purged" });
  talk.receive(event("message", "second", "message.purged"));
  await settle();
  expect(waiting()).toEqual([]);
  expect(ids()).toEqual(["first"]);

  engine.bursts.set("b", { ...burst, state: "finished" });
  engine.seq++;
  talk.receive(event("burst", "b", "burst.finished"));
  await settle();
  expect(talk.shown().burst).toBeUndefined();
});

test("the end of one burst does not take the next one away", async () => {
  await talk.load();
  const burst = (id: string, state: string): Burst => ({
    id,
    session_id: "s",
    thread_id: null,
    message_id: null,
    state,
    hops: 0,
    question: null,
    waits_for_place: null,
  });
  talk.putBurst({ seq: 1, value: burst("one", "running") });
  talk.putBurst({ seq: 3, value: burst("two", "running") });
  talk.putBurst({ seq: 4, value: burst("one", "finished") });
  expect(talk.shown().burst?.id).toBe("two");
  talk.putBurst({ seq: 6, value: burst("two", "finished") });
  expect(talk.shown().burst).toBeUndefined();
  // An answer from before it was over, which was slower.
  talk.putBurst({ seq: 5, value: burst("two", "running") });
  expect(talk.shown().burst).toBeUndefined();
  talk.putBurst({ seq: 7, value: burst("three", "running") });
  expect(talk.shown().burst?.id).toBe("three");
});

test("a reply waits for its turn, and an older answer can't say so later", async () => {
  await talk.load();
  const burst: Burst = {
    id: "b",
    session_id: "s",
    thread_id: null,
    message_id: null,
    state: "running",
    hops: 0,
    question: null,
    waits_for_place: "margo",
  };
  // Neither is an event, so both answers have the same number.
  engine.bursts.set("b", burst);
  engine.hold();
  talk.refreshBurst("b");
  engine.bursts.set("b", { ...burst, waits_for_place: null });
  talk.refreshBurst("b");
  await settle();
  expect(engine.asked.filter((it) => it === "burst b")).toHaveLength(1);
  const seen: unknown[] = [];
  talk.watch(() => seen.push(talk.shown().burst?.waits_for_place));
  await engine.release();
  expect(seen).toEqual(["margo", null]);
});

test("one that was taken back does not come back with an older answer", async () => {
  await talk.load();
  const message = engine.say("a", { state: "queued", place: null });
  const answer = { seq: engine.seq, value: structuredClone(message) };
  talk.receive(event("message", "a", "message.queued"));
  await settle();
  expect(talk.shown().waiting).toHaveLength(1);
  engine.change("a", { body: "purged" });
  talk.receive(event("message", "a", "message.purged"));
  await settle();
  // The answer to sending it, for example.
  talk.put(answer);
  expect(talk.shown().waiting).toEqual([]);
  // The same when a list says that it is not there any more.
  const other = engine.say("b", { state: "queued", place: null });
  talk.put({ seq: engine.seq, value: other });
  expect(talk.shown().waiting).toHaveLength(1);
  const before = engine.seq;
  engine.change("b", { body: "purged" });
  await talk.load();
  talk.put({ seq: before, value: other });
  expect(talk.shown().waiting).toEqual([]);
});

test("after a lost connection the parts meet, or the old one goes", async () => {
  for (let i = 1; i <= 80; i++) engine.say(`m${i}`);
  await talk.load();
  await talk.loadEarlier();
  expect(ids()).toHaveLength(80);
  engine.say("new");
  await talk.load();
  expect(ids()).toHaveLength(81);
  expect(talk.shown().more).toBe(false);
  for (let i = 0; i < 90; i++) engine.say(`late${i}`);
  await talk.load();
  expect(ids()).toHaveLength(60);
  expect(ids().at(-1)).toBe("late89");
  expect(talk.shown().more).toBe(true);
});

test("a purge reaches what was loaded before", async () => {
  for (let i = 1; i <= 80; i++) engine.say(`m${i}`);
  await talk.load();
  await talk.loadEarlier();
  expect(text("m1")).toBe("m1");
  for (const { id } of engine.all) engine.change(id, { body: "purged" });
  talk.receive(event("session", "s", "session.purged"));
  await settle();
  expect(talk.message("m1")).toBeUndefined();
  await talk.loadEarlier();
  for (const id of ids()) {
    expect(talk.message(id)?.message.body).toBe("purged");
    expect(talk.message(id)?.blocks).toBeUndefined();
  }
});

test("one that is before what is here does not jump in", async () => {
  for (let i = 1; i <= 80; i++) engine.say(`m${i}`);
  await talk.load();
  engine.change("m1", { body: "purged" });
  talk.receive(event("message", "m1", "message.purged"));
  await settle();
  expect(ids()).not.toContain("m1");
  expect(ids()).toHaveLength(60);
});

test("it tries again until it has something, and says when there is no such line", async () => {
  engine.fails = true;
  await talk.load();
  expect(talk.shown().phase).toBe("trying");
  engine.say("a");
  engine.fails = false;
  await vi.advanceTimersByTimeAsync(10_000);
  expect(talk.shown().phase).toBe("ready");
  expect(ids()).toEqual(["a"]);
  const other = new Conversation(
    { session: "none" },
    {
      ...engine,
      isGone: () => true,
      list: () => Promise.reject(new Error("no")),
    },
  );
  await other.load();
  expect(other.shown().phase).toBe("gone");
});

test("what came after the last one that was read is counted once, however it is drawn", () => {
  const chunks = [{ ids: ["a", "b"] }, { ids: ["c"] }, { ids: ["d", "e"] }];
  expect(newSince("e", chunks)).toBe(0);
  expect(newSince("c", chunks)).toBe(2);
  expect(newSince("a", chunks)).toBe(4);
  // The same messages in one piece.
  expect(newSince("c", [{ ids: ["a", "b", "c", "d", "e"] }])).toBe(2);
  // Nobody has gone up, or that message was deleted since.
  expect(newSince(undefined, chunks)).toBe(0);
  expect(newSince("gone", chunks)).toBe(0);
});
