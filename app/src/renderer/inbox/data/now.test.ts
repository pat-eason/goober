import type { Inbox } from "@goober/protocol";
import { beforeEach, expect, test, vi } from "vitest";

const { readInbox, isInboxFresh, lookAgain, sessionsSettled, sessions } =
  vi.hoisted(() => ({
    readInbox: vi.fn(),
    isInboxFresh: vi.fn(),
    lookAgain: vi.fn(),
    sessionsSettled: vi.fn(),
    sessions: new Map<string, { state: string }>(),
  }));
vi.mock("./inbox.ts", () => ({ readInbox, isInboxFresh, lookAgain }));
vi.mock("../../nav/data/workspace.ts", () => ({
  readAll: () => sessions,
  sessionsSettled,
}));
const { inboxNow } = await import("./now.ts");

const about = (session_id: string | null) => ({ about: { session_id } });
const list = (...ids: (string | null)[]) =>
  ({ items: ids.map(about) }) as unknown as Inbox;

beforeEach(() => {
  vi.resetAllMocks();
  isInboxFresh.mockReturnValue(true);
  sessions.clear();
  sessions.set("a", { state: "open" }).set("b", { state: "open" });
});

test("what is known is good enough while every session of it is open", async () => {
  const known = list("a", null, "b");
  readInbox.mockReturnValue(known);
  expect(await inboxNow()).toBe(known);
  expect(lookAgain).not.toHaveBeenCalled();
});

test("what was asked in a session that is being closed is asked for again after that", async () => {
  readInbox.mockReturnValue(list("a", "b"));
  sessions.set("a", { state: "closed" });
  let isStored = false;
  sessionsSettled.mockImplementation(async () => {
    await Promise.resolve();
    isStored = true;
  });
  lookAgain.mockImplementation(async () => (isStored ? list("b") : list("a")));
  expect(await inboxNow()).toEqual(list("b"));
});

test("what something has changed since is asked for again", async () => {
  readInbox.mockReturnValue(list());
  isInboxFresh.mockReturnValue(false);
  lookAgain.mockResolvedValue(list("a"));
  expect(await inboxNow()).toEqual(list("a"));
});

test("before anything is known it is asked for", async () => {
  readInbox.mockReturnValue(undefined);
  lookAgain.mockResolvedValue(list("a"));
  expect(await inboxNow()).toEqual(list("a"));
});
