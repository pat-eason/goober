import type { ReviewSent, Versioned } from "@goober/protocol";
import { beforeEach, expect, test, vi } from "vitest";

const { listeners, said } = vi.hoisted(() => ({
  listeners: new Set<(message: object) => void>(),
  said: { now: undefined as string | undefined },
}));
vi.mock("../../nav/data/workspace.ts", () => ({
  listen: (listener: (message: object) => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
}));
vi.mock("../../settings/parts/messages.ts", () => ({
  toast: ({ text }: { text: string }) => {
    said.now = text;
    return () => {
      const isThere = said.now === text;
      if (isThere) said.now = undefined;
      return isThere;
    };
  },
}));

vi.stubGlobal("window", { goober: { onStatus() {} } });

const { sayItWaits } = await import("./say-waits.ts");

const WAITS = "Goes to Claude Code when it has finished.";
const sent = {
  seq: 7,
  value: { send: { id: "a", reason: null }, run: null },
} as Versioned<ReviewSent>;
const tell = (message: object) => {
  for (const listener of [...listeners]) listener(message);
};
const event = (seq: number, kind: string, entity_id = "a") =>
  tell({ push: "event", seq, kind, entity_id });

beforeEach(() => {
  listeners.clear();
  sayItWaits(sent, "Claude Code");
});

test("it stays when what has led to the answer comes after it", () => {
  event(6, "review_send.queued");
  event(7, "review_send.queued");
  event(8, "review_send.sent", "another one");
  expect(said.now).toBe(WAITS);
});

test("when it goes, it says so", () => {
  event(8, "review_send.sent");
  expect(said.now).toBe("Sent to Claude Code.");
  expect(listeners.size).toBe(0);
});

test("when it waits for something else or was taken back, it goes away", () => {
  event(8, "review_send.waits");
  expect(said.now).toBeUndefined();
  sayItWaits(sent, "Claude Code");
  event(9, "review_send.cancelled");
  expect(said.now).toBeUndefined();
});

test("an engine that was started again sends nothing", () => {
  tell({ push: "subscribed", seq: 7 });
  expect(said.now).toBeUndefined();
});

test("nobody hears of it who has closed the message", () => {
  said.now = undefined;
  event(8, "review_send.sent");
  expect(said.now).toBeUndefined();
});
