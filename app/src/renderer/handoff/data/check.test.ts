import type {
  ConfirmTasks,
  LeaveOutTask,
  ReviewedTask,
  ReviewTasks,
  TaskReview,
} from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Check, type CheckState, isAllSeen, keyOf, markOf } from "./check.ts";
import { refused } from "./for-tests.ts";

const reviewed = (id: string, revision = 1) =>
  ({ task: { id, revision } }) as ReviewedTask;

const review = (id: string, ...tasks: ReviewedTask[]) =>
  ({
    review_id: id,
    expires_in_ms: 30 * 60_000,
    tasks,
    left_out: [],
    problem: null,
  }) as unknown as TaskReview;

const confirmed = () =>
  Promise.resolve({
    value: { outcome: "confirmed", confirmation_id: "c" } as never,
  });

let next: TaskReview;
let outcome: () => Promise<{ value: never }>;
let check: Check;

const engine = {
  review: vi.fn((_: ReviewTasks) => Promise.resolve({ value: next })),
  leaveOut: vi.fn((_: LeaveOutTask) => Promise.resolve({ value: next })),
  confirm: vi.fn((_: ConfirmTasks) => outcome()),
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  next = review("r1", reviewed("a"), reviewed("b"));
  outcome = confirmed;
  check = new Check({ project_id: "p", session_id: "s" }, engine);
});
afterEach(() => vi.useRealTimers());

const seeAll = () => {
  for (const each of check.state().review?.tasks ?? [])
    check.noteSeen(keyOf(each));
};

test("only what was on the screen to its end can be confirmed", async () => {
  await check.look("claude");
  check.noteSeen("a 1");
  expect(isAllSeen(check.state())).toBe(false);
  expect(await check.confirm()).toBeUndefined();
  expect(engine.confirm).not.toHaveBeenCalled();

  check.noteSeen("b 1");
  expect(isAllSeen(check.state())).toBe(true);
  expect(await check.confirm()).toBe("c");
  expect(engine.confirm).toHaveBeenCalledWith({
    review_id: "r1",
    items_seen: ["a", "b"],
  });
});

test("one that says something else has to be read again, and the others don't", async () => {
  await check.look("claude");
  seeAll();
  next = review("r2", reviewed("a", 2), reviewed("b"));
  check.changed();
  await vi.advanceTimersByTimeAsync(0);
  expect(isAllSeen(check.state())).toBe(false);
  check.noteSeen("a 2");
  expect(isAllSeen(check.state())).toBe(true);
});

test("when the tasks changed before the click arrived, the new ones are shown", async () => {
  await check.look("claude");
  seeAll();
  outcome = () =>
    Promise.resolve({
      value: {
        outcome: "tasks_changed",
        ...review("r2", reviewed("a", 2)),
      } as never,
    });
  expect(await check.confirm()).toBeUndefined();
  expect(check.state()).toMatchObject({
    busy: false,
    review: { review_id: "r2" },
  });
  expect(isAllSeen(check.state())).toBe(false);
  // The user is told that their click did nothing, and what is different. That
  // counts from what they were shown first.
  const told = { is: "too_late", before: { review_id: "r1" } };
  expect(check.state().news).toMatchObject(told);
  next = review("r3", reviewed("a", 3));
  check.changed();
  await vi.advanceTimersByTimeAsync(0);
  expect(check.state().news).toMatchObject(told);
  seeAll();
  outcome = confirmed;
  expect(await check.confirm()).toBe("c");
  expect(check.state().news).toBeUndefined();
});

test("what comes meanwhile is news, and what the user does is not", async () => {
  const news = () => check.state().news;
  await check.look("claude");
  expect(news()).toBeUndefined();
  // Something else has happened in the project.
  next = review("r2", reviewed("a"), reviewed("b"));
  check.changed();
  await vi.advanceTimersByTimeAsync(0);
  expect(news()).toBeUndefined();
  next = review("r3", reviewed("a"));
  check.changed();
  await vi.advanceTimersByTimeAsync(0);
  expect(news()).toMatchObject({
    is: "meanwhile",
    before: { review_id: "r2" },
  });
  // It counts from what they have read by now.
  seeAll();
  next = review("r3b", reviewed("a"), reviewed("b"));
  check.changed();
  await vi.advanceTimersByTimeAsync(0);
  expect(news()).toMatchObject({
    is: "meanwhile",
    before: { review_id: "r3" },
  });

  next = review("r4", reviewed("a"), reviewed("c"));
  await check.leaveOut("b", true);
  expect(news()).toBeUndefined();
  // They were not here for this one.
  next = review("r5", reviewed("c"));
  await check.look("claude");
  expect(news()).toBeUndefined();
  // An answer that was on its way when they did something is not told either.
  next = review("r6", reviewed("d"));
  check.changed();
  const own = check.look("claude");
  await own;
  await vi.advanceTimersByTimeAsync(0);
  expect(news()).toBeUndefined();
});

test("one can be left out and put back, and that is the engine's to keep", async () => {
  await check.look("claude");
  next = review("r2", reviewed("b"));
  await check.leaveOut("a", true);
  expect(engine.leaveOut).toHaveBeenCalledWith({
    review_id: "r1",
    task_id: "a",
    leave_out: true,
  });
  expect(check.state().review?.review_id).toBe("r2");
});

test("another tool has a review of its own", async () => {
  await check.look("claude");
  const other = check.look("codex");
  // What was made for the first one can't be confirmed for the second.
  expect(check.state().review).toBeUndefined();
  await other;
  expect(engine.review).toHaveBeenLastCalledWith({
    project_id: "p",
    session_id: "s",
    tool: "codex",
  });
});

test("a review that is over is asked for again, and says why", async () => {
  await check.look("claude");
  seeAll();
  outcome = () => refused("preview_over");
  next = review("r2", reviewed("a"), reviewed("b"));
  expect(await check.confirm()).toBeUndefined();
  await vi.advanceTimersByTimeAsync(0);
  expect(check.state().review?.review_id).toBe("r2");
  expect(check.state().news?.is).toBe("too_late");
  // Read is read: they say the same.
  outcome = confirmed;
  expect(await check.confirm()).toBe("c");
});

test("what was confirmed and doesn't count any more is compared with what there is now", async () => {
  await check.look("claude");
  seeAll();
  await check.confirm();
  // The page had a look in between. That isn't what the user said yes to.
  next = review("r2", reviewed("a", 2), reviewed("b"));
  check.changed();
  await vi.advanceTimersByTimeAsync(0);
  check.isOver();
  await check.look("claude");
  expect(check.state().news).toMatchObject({
    is: "over",
    before: { review_id: "r1" },
  });
  // It is told once.
  await check.look("claude");
  expect(check.state().news).toBeUndefined();
  // It was for the other tool, so there is nothing to compare.
  seeAll();
  await check.confirm();
  check.isOver();
  await check.look("codex");
  expect(check.state().news).toBeUndefined();
});

test("a task is called new only when there was something before", () => {
  const since = (id: string, since_last: string, revision = 1) =>
    ({ ...reviewed(id, revision), since_last }) as ReviewedTask;
  const marks = (tasks: ReviewedTask[], news?: CheckState["news"]) =>
    tasks.map((each) =>
      markOf(each, { ...check.state(), review: review("r", ...tasks), news }),
    );
  // In the first one all of them are, and it says nothing.
  expect(marks([since("a", "new"), since("b", "new")])).toEqual([
    undefined,
    undefined,
  ]);
  expect(
    marks([since("a", "new"), since("b", "same"), since("c", "changed")]),
  ).toEqual(["new", undefined, "changed"]);
  // What is different since the user looked, and what they had left out by then.
  const before = {
    ...review("q", reviewed("a"), reviewed("b")),
    left_out: [{ id: "d", revision: 1 }],
  } as unknown as TaskReview;
  expect(
    marks(
      [
        since("a", "new"),
        since("b", "new", 2),
        since("c", "new"),
        since("d", "new"),
      ],
      { is: "meanwhile", before },
    ),
  ).toEqual([undefined, "changed", "new", undefined]);
});

test("it is looked at again before it is over, and not once the page is gone", async () => {
  await check.look("claude");
  await vi.advanceTimersByTimeAsync(30 * 60_000 - 15_000);
  expect(engine.review).toHaveBeenCalledTimes(2);
  check.rest();
  await vi.advanceTimersByTimeAsync(60 * 60_000);
  expect(engine.review).toHaveBeenCalledTimes(2);
});
