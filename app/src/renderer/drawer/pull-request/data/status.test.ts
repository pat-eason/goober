import type { PrRead, PrRefreshed, PrStatus } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Delivery } from "../../../../preload/api.ts";
import { type Known, PullRequestStatus } from "./status.ts";

const FOLDER = "f";
const ASKED = { folder_id: FOLDER, owner: "acme", name: "shop", branch: "b" };
const OFF: PrStatus = { state: "off", notice: "", asks: [ASKED] };
const NOT_READ: PrStatus = { state: "not_read", asked: ASKED };

const read = (summary: string) =>
  ({ state: "read", summary }) as { state: "read" } & PrRead;
const problem = (asked: typeof ASKED | null): PrStatus => ({
  state: "problem",
  problem: { code: "no_remote", message: "" },
  asked,
});

/** Everything that the engine heard, in that order. */
let heard: string[];
/** What it answers. A promise is an answer that takes its time. */
let answer: () => PrStatus | Promise<PrStatus>;
let watching: () => Promise<unknown>;
let refreshed: () => Promise<PrRefreshed>;
/** Each that was started, so that none goes on into the next test. */
let ends: (() => void)[];

beforeEach(() => {
  vi.useFakeTimers();
  heard = [];
  answer = () => read("one");
  watching = async () => ({});
  refreshed = async () => ({ started: true, wait_ms: 0 });
  ends = [];
});
afterEach(() => {
  for (const end of ends) end();
  vi.useRealTimers();
});

function start(now = { isFollowing: true, isVisible: true }) {
  const status = new PullRequestStatus(
    FOLDER,
    {
      async status() {
        heard.push("status");
        return answer();
      },
      async watch(checks) {
        heard.push(checks ? "watch checks" : "watch");
        return watching();
      },
      async unwatch() {
        heard.push("unwatch");
      },
      async refresh() {
        heard.push("refresh");
        return refreshed();
      },
    },
    now,
  );
  const show = (checks: boolean) => {
    const end = status.show(checks);
    ends.push(end);
    return end;
  };
  return { status, show };
}
/** Everything that needs no time to pass. */
const settle = () => vi.advanceTimersByTimeAsync(0);
/** What it has heard since the last time. */
const news = () => heard.splice(0);
const summaryOf = ({ status }: Known) =>
  status?.state === "read" ? status.summary : status?.state;

const subscribed = { push: "subscribed" } as Delivery;
const changed = (folder_id = FOLDER) =>
  ({ push: "live", kind: "pr.changed", payload: { folder_id } }) as Delivery;
const files = (some: object) =>
  ({
    push: "live",
    kind: "files.changed",
    payload: { workspace_id: FOLDER, git_changed: false, ...some },
  }) as Delivery;
const event = (entity_type: string) =>
  ({ push: "event", entity_type }) as Delivery;

// When it asks ----------------------------------------------------------------------

test("nobody is asked before somebody looks, and it is watched after that", async () => {
  const { status, show } = start();
  status.receive(changed());
  status.askAgain();
  await settle();
  expect(news()).toEqual([]);
  show(false);
  await settle();
  // Once more after the watch began, for what came in between.
  expect(news()).toEqual(["status", "watch", "status"]);
  expect(summaryOf(status.known())).toBe("one");
});

test("subscribe_then_watch: it is watched only once the page follows the events", async () => {
  const { status, show } = start({ isFollowing: false, isVisible: true });
  show(true);
  await settle();
  expect(news()).toEqual(["status"]);
  status.receive(subscribed);
  await settle();
  const after = news();
  expect(after).toContain("watch checks");
  expect(after).not.toContain("unwatch");
  // A new connection knows of nothing.
  status.receive(subscribed);
  await settle();
  expect(news()).toContain("watch checks");
});

test("where it is off nothing is watched, until it is turned on", async () => {
  answer = () => OFF;
  const { status, show } = start();
  show(true);
  await settle();
  expect(news()).toEqual(["status"]);
  answer = () => NOT_READ;
  status.receive(event("project"));
  await vi.advanceTimersByTimeAsync(100);
  expect(news()).toEqual(["status", "watch checks", "status"]);
  // And when another window turns it off again there is nothing left to end.
  answer = () => OFF;
  status.receive(event("project"));
  await vi.advanceTimersByTimeAsync(100);
  expect(news()).not.toContain("watch checks");
});

test("without anything to ask GitHub about only the open part is watched", async () => {
  answer = () => problem(null);
  const { show } = start();
  show(false);
  await settle();
  expect(news()).toEqual(["status"]);
  const end = show(true);
  await settle();
  expect(news()).toContain("watch checks");
  end();
  await settle();
  expect(news()).toEqual(["unwatch"]);
});

test("a hidden window watches nothing, and begins again when it is back", async () => {
  const { status, show } = start();
  show(true);
  await settle();
  news();
  status.setVisible(false);
  await settle();
  expect(news()).toEqual(["unwatch"]);
  status.receive(changed());
  status.askAgain();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(news()).toEqual([]);
  status.setVisible(true);
  await settle();
  expect(news().slice(0, 2).sort()).toEqual(["status", "watch checks"]);
});

test("the button and the list are one watch, and it says when the list is shown", async () => {
  const { show } = start();
  show(false);
  await settle();
  news();
  const end = show(true);
  await settle();
  expect(news()).toEqual(["watch checks", "status"]);
  end();
  await settle();
  expect(news()).toEqual(["watch", "status"]);
});

test("from one session to the next it goes on, and after a moment it ends", async () => {
  const { status, show } = start();
  const end = show(false);
  await settle();
  news();
  end();
  await vi.advanceTimersByTimeAsync(500);
  const next = show(false);
  await vi.advanceTimersByTimeAsync(2_000);
  expect(news()).toEqual([]);
  expect(summaryOf(status.known())).toBe("one");
  next();
  await vi.advanceTimersByTimeAsync(1_000);
  expect(news()).toEqual(["unwatch"]);
  // Names that others wrote don't stay in the page.
  expect(status.known().status).toBeUndefined();
});

test("a watch that did not begin is tried again, less and less often", async () => {
  watching = async () => {
    throw new Error("no connection");
  };
  const { show } = start();
  show(false);
  await vi.advanceTimersByTimeAsync(0);
  const tries = () => news().filter((it) => it === "watch").length;
  expect(tries()).toBe(1);
  await vi.advanceTimersByTimeAsync(1_000);
  expect(tries()).toBe(1);
  await vi.advanceTimersByTimeAsync(1_000);
  expect(tries()).toBe(0);
  await vi.advanceTimersByTimeAsync(60_000);
  const some = tries();
  expect(some).toBeGreaterThan(1);
  expect(some).toBeLessThan(8);
  watching = async () => ({});
  await vi.advanceTimersByTimeAsync(30_000);
  expect(tries()).toBe(1);
  await vi.advanceTimersByTimeAsync(120_000);
  expect(tries()).toBe(0);
});

test("what is told of another folder is not its business", async () => {
  const { status, show } = start();
  show(true);
  await settle();
  news();
  status.receive(changed("other"));
  await settle();
  expect(news()).toEqual([]);
  answer = () => read("two");
  status.receive(changed());
  await settle();
  expect(news()).toEqual(["status"]);
  expect(summaryOf(status.known())).toBe("two");
});

test("a commit in the folder is noticed, which nobody tells of", async () => {
  const { status, show } = start();
  const end = show(false);
  await settle();
  news();
  await vi.advanceTimersByTimeAsync(9_999);
  expect(news()).toEqual([]);
  answer = () => read("two");
  await vi.advanceTimersByTimeAsync(1);
  // Nothing says that the last answer is wrong, so nothing changes until then.
  expect(status.known()).toMatchObject({ doubt: undefined });
  expect(summaryOf(status.known())).toBe("two");
  await vi.advanceTimersByTimeAsync(60_000);
  expect(news()).toEqual(Array(7).fill("status"));
  // While the files are on display too, the engine does tell.
  status.receive(files({ git_changed: true }));
  await settle();
  expect(news()).toEqual(["status"]);
  status.receive(files({}));
  status.receive(files({ git_changed: true, workspace_id: "other" }));
  await settle();
  expect(news()).toEqual([]);
  end();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(news()).toEqual(["unwatch"]);
});

test("where it is off nobody asks again without a reason", async () => {
  answer = () => OFF;
  const { show } = start();
  show(true);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(news()).toEqual(["status"]);
});

test("many events are one question", async () => {
  const { status, show } = start();
  show(true);
  await settle();
  news();
  for (let count = 0; count < 20; count++) status.receive(event("workspace"));
  status.receive(event("message"));
  await vi.advanceTimersByTimeAsync(1_000);
  expect(news().filter((it) => it === "status").length).toBeLessThan(4);
});

// How good an answer is --------------------------------------------------------------

/** It is shown, and the next answer waits until the test gives it. */
async function shown() {
  const it = start();
  it.show(true);
  await settle();
  news();
  const next = Promise.withResolvers<PrStatus>();
  answer = () => next.promise;
  return { ...it, next };
}

test("ask_again_on_front: it is in doubt at once, and after a moment it is from before", async () => {
  const { status, next } = await shown();
  status.askAgain();
  expect(status.known().doubt).toBe("new");
  await vi.advanceTimersByTimeAsync(399);
  expect(status.known().doubt).toBe("new");
  await vi.advanceTimersByTimeAsync(1);
  expect(status.known().doubt).toBe("long");
  // Another reason to ask makes it no newer.
  status.askAgain();
  expect(status.known().doubt).toBe("long");
  expect(news()).toEqual(["status"]);
  answer = () => read("two");
  next.resolve(read("one"));
  await settle();
  expect(status.known()).toMatchObject({ doubt: undefined });
  expect(summaryOf(status.known())).toBe("two");
});

test("ask_again_on_wake: it falls asleep in doubt, and only an answer from after it ends that", async () => {
  const { status, next } = await shown();
  // This question is from before the Mac slept.
  status.receive(changed());
  expect(news()).toEqual(["status"]);
  status.setAsleep(true);
  expect(status.known().doubt).toBe("long");
  next.resolve(read("before"));
  await settle();
  expect(summaryOf(status.known())).toBe("before");
  expect(status.known().doubt).toBe("long");
  // It takes a moment until it really sleeps, and nobody asks in it.
  status.receive(changed());
  await settle();
  expect(news()).toEqual(["unwatch"]);

  const second = Promise.withResolvers<PrStatus>();
  answer = () => second.promise;
  status.setAsleep(false);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(news().slice(0, 2).sort()).toEqual(["status", "watch checks"]);
  expect(status.known().doubt).toBe("long");
  second.resolve(read("after"));
  await settle();
  expect(summaryOf(status.known())).toBe("after");
  expect(status.known().doubt).toBeUndefined();
});

test("ask_again_on_wake: also when nobody said that it would sleep", async () => {
  const { status } = await shown();
  status.setAsleep(false);
  expect(status.known().doubt).toBe("long");
  expect(news()).toEqual(["status"]);
});

test("a Mac that did not sleep after all is awake once the user is back", async () => {
  const { status, next } = await shown();
  status.setAsleep(true);
  await settle();
  expect(news()).toEqual(["unwatch"]);
  status.askAgain();
  next.resolve(read("two"));
  await settle();
  expect(news()).toContain("watch checks");
  expect(status.known().doubt).toBeUndefined();
});

test("it is in doubt from when the window is hidden, not from when it is back", async () => {
  const { status, next } = await shown();
  status.setVisible(false);
  expect(status.known().doubt).toBe("long");
  status.setVisible(true);
  expect(status.known().doubt).toBe("long");
  next.resolve(read("two"));
  await settle();
  expect(status.known().doubt).toBeUndefined();
});

test("the first answer is in doubt as well, when the Mac slept before it came", async () => {
  const first = Promise.withResolvers<PrStatus>();
  answer = () => first.promise;
  const { status, show } = start();
  show(false);
  await settle();
  status.setAsleep(true);
  first.resolve(read("before"));
  await settle();
  expect(status.known().doubt).toBe("long");
});

test("without an answer the last one stays, and says why it is no newer", async () => {
  const { status } = await shown();
  const lost = new Error("no connection");
  answer = () => Promise.reject(lost);
  status.receive(changed());
  await settle();
  expect(summaryOf(status.known())).toBe("one");
  expect(status.known().problem).toBe(lost);
  answer = () => read("two");
  await vi.advanceTimersByTimeAsync(1_000);
  expect(summaryOf(status.known())).toBe("two");
  expect(status.known().problem).toBeUndefined();
});

// A click ---------------------------------------------------------------------------

test("a look that was asked for ends with the news, or after a while without any", async () => {
  const { status, show } = start();
  show(true);
  await settle();
  news();
  void status.lookAgain();
  void status.lookAgain();
  await settle();
  expect(news()).toEqual(["refresh"]);
  expect(status.known().isLooking).toBe(true);
  status.receive(changed());
  await settle();
  expect(status.known().isLooking).toBe(false);

  void status.lookAgain();
  await vi.advanceTimersByTimeAsync(74_000);
  expect(status.known().isLooking).toBe(true);
  await vi.advanceTimersByTimeAsync(2_000);
  expect(status.known().isLooking).toBe(false);
});

test("a click that comes too early waits, and asks nobody meanwhile", async () => {
  refreshed = async () => ({ started: false, wait_ms: 6_000 });
  const { status, show } = start();
  show(true);
  await settle();
  void status.lookAgain();
  await settle();
  expect(status.known()).toMatchObject({ isLooking: false });
  expect(status.known().freeAt).toBeDefined();
  news();
  void status.lookAgain();
  await vi.advanceTimersByTimeAsync(5_999);
  expect(news()).toEqual([]);
  await vi.advanceTimersByTimeAsync(1);
  expect(status.known().freeAt).toBeUndefined();
});

test("a click where nobody watches begins to watch, which begins with a look", async () => {
  const { status, show } = start();
  show(true);
  await settle();
  refreshed = async () => {
    throw new Error("pr_not_watched");
  };
  news();
  void status.lookAgain();
  await settle();
  expect(news()).toEqual(
    expect.arrayContaining(["refresh", "watch checks", "status"]),
  );
  expect(status.known().isLooking).toBe(false);
});
