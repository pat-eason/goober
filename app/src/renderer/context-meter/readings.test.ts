import type { ContextReading, Event } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Line } from "../chat/data/conversation.ts";
import { AllReadings, changedBy, type Known } from "./readings.ts";

const MAIN: Line = { session: "s", thread: undefined };
const THREAD: Line = { session: "s", thread: "t" };
const OTHER: Line = { session: "other", thread: undefined };

const reading = (agent_id: string, tokens: number): ContextReading => ({
  agent_id,
  provider: "anthropic",
  model: "claude-opus-5-5",
  window: 200_000,
  tokens,
  basis: "estimate",
  count: null,
  last_reply: null,
  nearly_full: false,
  parts: {
    instructions: 0,
    profile: 0,
    conversation: tokens,
    threads: 0,
    plan: 0,
  },
});

let seq = 0;
const event = (kind: string, data: Event["data"] = {}): Event => ({
  seq: ++seq,
  ts: seq,
  actor: "user",
  kind,
  entity_type: kind.split(".")[0] ?? "",
  entity_id: "x",
  data,
});
const inLine = ({ session, thread }: Line) => ({
  session_id: session,
  thread_id: thread ?? null,
});

/** An engine that keeps count of what it is asked. */
class Engine {
  asked: Line[] = [];
  answer: Known = [reading("margo", 100)];
  fails = false;
  #held: (() => void)[] | undefined;

  ask = async (line: Line): Promise<Known> => {
    this.asked.push(line);
    const held = this.#held;
    if (held) await new Promise<void>((resolve) => held.push(resolve));
    if (this.fails) throw new Error("not now");
    return this.answer;
  };
  hold(): void {
    this.#held = [];
  }
  async release(): Promise<void> {
    const held = this.#held ?? [];
    this.#held = undefined;
    for (const answer of held) answer();
    await vi.advanceTimersByTimeAsync(0);
  }
}

let engine: Engine;
let all: AllReadings;
const told = (kind: string, line?: Line) =>
  all.receive({
    push: "event",
    ...event(kind, line && inLine(line)),
  });
const soon = () => vi.advanceTimersByTimeAsync(1_000);

beforeEach(() => {
  vi.useFakeTimers();
  engine = new Engine();
  all = new AllReadings(engine.ask, 2);
});
afterEach(() => {
  vi.useRealTimers();
});

test("it asks when somebody begins to look, and tells them", async () => {
  const line = all.of(MAIN);
  expect(line.known()).toBeUndefined();
  await soon();
  expect(engine.asked).toEqual([]);
  const changed = vi.fn();
  line.watch(changed);
  // The bar above the field looks at the same one.
  all.of({ ...MAIN }).watch(() => {});
  await soon();
  expect(engine.asked).toEqual([MAIN]);
  expect(changed).toHaveBeenCalledTimes(1);
  expect(line.known()).toEqual([reading("margo", 100)]);
});

test("what an agent reads makes it ask again, once for several events", async () => {
  all.of(MAIN).watch(() => {});
  all.of(THREAD).watch(() => {});
  await soon();
  engine.asked = [];
  for (const kind of ["message.completed", "turn.started", "burst.finished"])
    told(kind, MAIN);
  await soon();
  expect(engine.asked).toEqual([MAIN]);
  told("message.completed", THREAD);
  await soon();
  expect(engine.asked).toEqual([MAIN, THREAD]);
  // Somebody joins, or what everybody reads is another text.
  told("session.agent_added");
  await soon();
  expect(engine.asked.slice(2)).toEqual([MAIN, THREAD]);
});

test("nothing else does", async () => {
  all.of(MAIN).watch(() => {});
  await soon();
  engine.asked = [];
  told("message.part_saved", MAIN);
  told("message.completed", OTHER);
  told("terminal.started", MAIN);
  told("coding_run.started", MAIN);
  told("setting.changed");
  all.receive({
    push: "live",
    kind: "message.delta",
    payload: inLine(MAIN),
  });
  await soon();
  expect(engine.asked).toEqual([]);
});

test("a line that nobody looks at costs nothing", async () => {
  const leave = all.of(MAIN).watch(() => {});
  await soon();
  engine.asked = [];
  told("message.completed", MAIN);
  leave();
  await soon();
  told("message.completed", MAIN);
  told("agent.updated");
  all.receive({ push: "subscribed", seq: 1 } as never);
  await soon();
  expect(engine.asked).toEqual([]);
  // Coming back shows what was known, and asks.
  expect(all.of(MAIN).known()).toHaveLength(1);
  all.of(MAIN).watch(() => {});
  await soon();
  expect(engine.asked).toEqual([MAIN]);
});

test("only a few of them are kept", async () => {
  const of = (session: string) => all.of({ session, thread: undefined });
  of("looked at").watch(() => {});
  for (const session of ["a", "b", "c", "d"]) {
    of(session).watch(() => {})();
    await soon();
  }
  expect(of("d").known()).toBeDefined();
  expect(of("a").known()).toBeUndefined();
  expect(of("looked at").known()).toBeDefined();
});

test("one question at a time, and the last answer is a new one", async () => {
  engine.hold();
  all.of(MAIN).watch(() => {});
  for (let i = 0; i < 5; i++) {
    told("message.completed", MAIN);
    await soon();
  }
  expect(engine.asked).toHaveLength(1);
  await engine.release();
  await soon();
  expect(engine.asked).toHaveLength(2);
});

test("without an answer the last one stays, and it asks when there is one", async () => {
  const line = all.of(MAIN);
  line.watch(() => {});
  await soon();
  engine.fails = true;
  told("message.completed", MAIN);
  await soon();
  expect(line.known()).toEqual([reading("margo", 100)]);
  engine.fails = false;
  engine.answer = [reading("margo", 200)];
  all.receive({ push: "subscribed", seq: 1 } as never);
  await soon();
  expect(line.known()).toEqual([reading("margo", 200)]);
});

test("who reads the same as before is the same object", async () => {
  engine.answer = [reading("margo", 100), reading("finch", 100)];
  const line = all.of(MAIN);
  line.watch(() => {});
  await soon();
  const before = line.known();
  engine.answer = [reading("margo", 100), reading("finch", 300)];
  told("message.completed", MAIN);
  await soon();
  expect(line.known()?.[0]).toBe(before?.[0]);
  expect(line.known()?.[1]?.tokens).toBe(300);
});

test("a deleted message can have been in any of them", () => {
  expect(changedBy(event("message.purged", inLine(MAIN)))).toBe("all");
  expect(changedBy(event("message.completed", inLine(THREAD)))).toEqual(THREAD);
  // What comes back is said in the line that it comes back to, too.
  expect(changedBy(event("thread.merged"))).toBe("all");
});
