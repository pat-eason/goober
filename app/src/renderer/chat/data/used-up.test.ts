import type { ClaudePlanUsedUp } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

type Asked = { session: string | undefined; say(answer: unknown): void };
const engine = vi.hoisted(() => ({
  tell: (_: { push: string; kind?: string }) => {},
  asked: [] as { session: string | undefined; say(answer: unknown): void }[],
}));
vi.mock("../../nav/data/workspace.ts", () => ({
  listen: (listener: typeof engine.tell) => {
    engine.tell = listener;
  },
}));
vi.mock("../../shell/engine.ts", () => ({
  call: (method: string, { session_id }: { session_id?: string }) => {
    expect(method).toBe("claude_plan.used_up");
    return new Promise((resolve, reject) => {
      const say = (answer: unknown) =>
        answer instanceof Error ? reject(answer) : resolve(answer);
      engine.asked.push({ session: session_id, say });
    });
  },
}));
let status = (_: { state: string }) => {};
const focused = new Set<() => void>();
vi.stubGlobal("window", {
  goober: {
    onStatus(handler: typeof status) {
      status = handler;
    },
  },
  addEventListener: (_: string, on: () => void) => focused.add(on),
  removeEventListener: (_: string, on: () => void) => focused.delete(on),
});
const { show, toldOf } = await import("./used-up.ts");

const YES: ClaudePlanUsedUp = {
  used_up: { resets_at: null, credits: "allowed" },
  yes_until: 9,
};
const FINE: ClaudePlanUsedUp = { used_up: null, yes_until: null };

/** Whom the engine was asked about since the last time. */
async function asked(): Promise<Asked[]> {
  await vi.advanceTimersByTimeAsync(100);
  return engine.asked.splice(0);
}
const sessions = async () => (await asked()).map(({ session }) => session);
const ends: (() => void)[] = [];
const open = (session: string) => {
  const end = show(session);
  ends.push(end);
  return end;
};
const back = () => {
  for (const on of focused) on();
};
const happens = (kind: string) => engine.tell({ push: "event", kind });

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  for (const end of ends.splice(0)) end();
  engine.asked.length = 0;
  vi.useRealTimers();
});

test("each session that is on the screen is asked about, and no other", async () => {
  back();
  engine.tell({ push: "subscribed" });
  expect(await asked()).toEqual([]);
  open("");
  open("s1");
  expect(await sessions()).toEqual([undefined, "s1"]);
  // The conversation and a thread beside it are one session.
  open("s1");
  expect(await sessions()).toEqual(["s1"]);
  back();
  expect(await sessions()).toEqual([undefined, "s1"]);
});

test.each([
  "burst.continued",
  "burst.waiting",
  "turn.started",
  "message.completed",
  "message.interrupted",
  "session.purged",
])("after %s it is asked again, wherever that was", async (kind) => {
  open("s1");
  await asked();
  happens(kind);
  expect(await sessions()).toEqual(["s1"]);
  happens("message.queued");
  expect(await sessions()).toEqual([]);
});

test("the window comes back, it is connected again and a reply has ended: once", async () => {
  open("s1");
  await asked();
  back();
  engine.tell({ push: "subscribed" });
  await vi.advanceTimersByTimeAsync(20);
  happens("message.completed");
  happens("burst.waiting");
  expect(await sessions()).toEqual(["s1"]);
});

test("only the answer to the last question counts", async () => {
  open("s1");
  const [first] = await asked();
  expect(toldOf("s1")).toBeUndefined();
  back();
  const [second] = await asked();
  second?.say(YES);
  first?.say(FINE);
  await asked();
  expect(toldOf("s1")).toEqual(YES);
  // Until there is another answer this one stays. Without one nobody knows.
  back();
  const [third] = await asked();
  expect(toldOf("s1")).toEqual(YES);
  third?.say(new Error("not connected"));
  await asked();
  expect(toldOf("s1")).toBeUndefined();
});

test("a yes is claimed no longer than there is an engine that knows it", async () => {
  open("s1");
  (await asked())[0]?.say(YES);
  await asked();
  status({ state: "connected" });
  expect(toldOf("s1")).toEqual(YES);
  status({ state: "connecting" });
  expect(toldOf("s1")).toBeUndefined();
  engine.tell({ push: "subscribed" });
  (await asked())[0]?.say(FINE);
  await asked();
  expect(toldOf("s1")).toEqual(FINE);
});

test("nothing is kept of a session that was left", async () => {
  const leave = show("s1");
  const [first] = await asked();
  first?.say(YES);
  await asked();
  back();
  const [late] = await asked();
  leave();
  expect(toldOf("s1")).toBeUndefined();
  late?.say(YES);
  await asked();
  expect(toldOf("s1")).toBeUndefined();
  expect(focused.size).toBe(0);
});
