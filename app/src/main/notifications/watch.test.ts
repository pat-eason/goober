import type { InboxItem, Method, Outcome } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Delivery, EngineStatus } from "../../preload/api.ts";
import { nameOf } from "../../renderer/tools/names.ts";
import type { Outlet } from "../engine/outlet.ts";
import { type AllWaiting, WaitingWatch } from "./watch.ts";

const CANARY = "rm -rf canary";
const TOOL = "codex";

let items: InboxItem[];
let asked: Method[];
let followed: { seq: number; outlet: Outlet }[];
let tell: (status: EngineStatus) => void;
let told: AllWaiting[];
let isThere: boolean;

const connected: EngineStatus = {
  state: "connected",
  version: "1",
  services: [],
};

beforeEach(() => {
  vi.useFakeTimers();
  [items, asked, followed, told, isThere] = [[], [], [], [], true];
  const watch = new WaitingWatch(
    {
      status: { state: "connecting" },
      onStatus(listener) {
        tell = listener;
        return () => {};
      },
      async invoke(method): Promise<Outcome> {
        asked.push(method);
        if (!isThere) return { error: { code: "not_connected", message: "" } };
        const count = { open: items.length, stopped: 0, later: 0 };
        return { result: { seq: 7, value: { count, items, later: [] } } };
      },
      subscribe: (seq, outlet) => followed.push({ seq, outlet }),
    },
    (all) => told.push(all),
  );
  watch.start();
});
afterEach(() => vi.useRealTimers());

const item = (id: string, more: object = {}): InboxItem =>
  ({
    id,
    version: "1",
    kind: "run_asks",
    title: "A coding agent waits for your answer",
    waits: CANARY,
    names: { project: "checkout", session: null, thread: CANARY, agent: null },
    about: { run_id: "a-run", tool: TOOL },
    detail: { question: { question: { command: CANARY }, last_step: null } },
    context: [{ text: CANARY }],
    ...more,
  }) as unknown as InboxItem;

const after = (milliseconds: number) =>
  vi.advanceTimersByTimeAsync(milliseconds);
const happened = (entity_type: string, kind = `${entity_type}.changed`) => {
  const event = { push: "event", seq: 8, entity_type, kind, data: {} };
  followed.at(-1)?.outlet.post(event as unknown as Delivery);
};

test("it asks once there is an engine, and again after what can change it", async () => {
  await after(1_000);
  expect(asked).toEqual([]);
  items = [item("a")];
  tell(connected);
  await after(0);
  expect(asked).toEqual(["inbox.items"]);
  expect(followed.map(({ seq }) => seq)).toEqual([7]);
  for (const _ of "several at once") happened("coding_run");
  happened("message");
  await after(1_000);
  expect(asked).toHaveLength(2);
  happened("message");
  await after(1_000);
  expect(asked).toHaveLength(2);
});

test("only names leave, and nothing that somebody else wrote", async () => {
  items = [item("a")];
  tell(connected);
  await after(0);
  expect(told).toEqual([
    {
      open: 1,
      items: [
        {
          id: "a",
          version: "1",
          kind: "run_asks",
          title: `${nameOf(TOOL)} waits for your answer`,
          project: "checkout",
          session: null,
        },
      ],
    },
  ]);
  expect(JSON.stringify(told)).not.toContain("canary");
});

test("each message is dealt with, and a new start of the events is followed", async () => {
  tell(connected);
  await after(0);
  const said: unknown[] = [];
  followed[0]?.outlet.onMessage((message) => said.push(message));
  happened("message");
  happened("coding_run");
  await after(0);
  expect(said).toEqual([1, 1]);
  followed[0]?.outlet.post({ push: "resync_required" });
  await after(1_000);
  expect(followed).toHaveLength(2);
  // The connection was lost and is back. The same events go on.
  tell({ state: "reconnecting", cause: "lost" });
  tell(connected);
  await after(1_000);
  expect(followed).toHaveLength(2);
  expect(asked).toHaveLength(3);
});

test("a request ends by itself, so it asks then", async () => {
  const expires_at = Date.now() + 60_000;
  items = [item("a", { kind: "request", detail: { request: { expires_at } } })];
  tell(connected);
  await after(59_000);
  expect(asked).toHaveLength(1);
  items = [];
  await after(2_000);
  expect(told.at(-1)?.open).toBe(0);
  await after(100_000);
  expect(asked).toHaveLength(2);
});

test("without an answer nothing is told", async () => {
  isThere = false;
  tell(connected);
  await after(1_000);
  expect(told).toEqual([]);
  expect(followed).toEqual([]);
});
