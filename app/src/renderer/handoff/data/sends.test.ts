import { expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";
import { sent } from "./for-tests.ts";

const { asked, listeners } = vi.hoisted(() => ({
  asked: vi.fn(),
  listeners: new Set<(message: Delivery) => void>(),
}));
vi.stubGlobal("window", { goober: { onStatus() {}, onDelivery() {} } });
vi.mock("../../nav/data/workspace.ts", () => ({
  listen: (listener: (message: Delivery) => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
}));
vi.mock("../../shell/engine.ts", () => ({ call: asked }));
const { canChange, knownSends, putSend, returnedIn, waitingIn } = await import(
  "./sends.ts"
);

const event = (kind: string) =>
  ({ push: "event", kind, entity_id: "x", data: {} }) as unknown as Delivery;

test("a change of the plan counts only while something waits", () => {
  const waits = [sent("a", "queued")];
  for (const kind of ["task.changed", "decision.decided", "document.changed"]) {
    expect(canChange(waits, event(kind)), kind).toBe(true);
    expect(canChange([sent("a")], event(kind)), kind).toBe(false);
  }
  for (const known of [undefined, [], waits]) {
    expect(canChange(known, event("review_send.sent"))).toBe(true);
    expect(canChange(known, event("message.purged"))).toBe(true);
    expect(canChange(known, event("coding_run.done"))).toBe(false);
  }
});

test("what waits, and what came back and nobody has looked at", () => {
  const back = sent("b", "returned_to_draft");
  expect(waitingIn(undefined)).toBeUndefined();
  expect(waitingIn([back, sent("a")])).toBeUndefined();
  expect(waitingIn([back, sent("c", "queued")])?.send.id).toBe("c");
  expect(returnedIn([back], "b")).toBe(back);
  // The user has handed off something else since.
  expect(returnedIn([back], "c")).toBeUndefined();
  expect(returnedIn([back], undefined)).toBeUndefined();
  // It went after all.
  expect(returnedIn([sent("b")], "b")).toBeUndefined();
});

test("the answer to the click is there at once, and no text stays that was deleted", () => {
  putSend("s", sent("a", "queued"));
  putSend("s", sent("b"));
  putSend("s", sent("a"));
  expect(knownSends("s")?.map(({ send }) => send.id)).toEqual(["a", "b"]);
  for (const listener of [...listeners]) listener(event("document.purged"));
  expect(knownSends("s")).toBeUndefined();
  expect(asked).not.toHaveBeenCalled();
});
