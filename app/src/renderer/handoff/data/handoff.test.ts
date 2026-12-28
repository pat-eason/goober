import type {
  CodingRun,
  HandoffConfirmed,
  HandoffPreview,
  HandoffPreviewed,
  HandoffSend,
  PreviewHandoff,
  StartHandoff,
} from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { build, openTool, preview, refused, sent, task } from "./for-tests.ts";
import { Handoff, type Wish } from "./handoff.ts";

const SIZE = { cols: 80, rows: 24 };
const WISH: Wish = {
  from: "m",
  tool: "claude",
  text: "Build it.",
  tasks: { kind: "none" },
};
const OTHER_BRANCH = { ...preview().folder, branch: "other" };

interface Asked<T> {
  params: T;
  answer: (value: unknown) => Promise<void>;
  refuse: (code: string) => Promise<void>;
}

let previews: Asked<PreviewHandoff>[];
let starts: Asked<StartHandoff>[];
let runs: CodingRun[];
let sends: HandoffSend[];
let handoff: Handoff;

const settle = () => vi.advanceTimersByTimeAsync(0).then(() => {});

/** Kept until the test answers it. */
function waiting<T, R>(list: Asked<T>[]) {
  return (params: T) =>
    new Promise<{ value: R }>((resolve, reject) => {
      list.push({
        params,
        answer: (value) => {
          resolve({ value: value as R });
          return settle();
        },
        refuse: (code) => {
          refused(code).catch(reject);
          return settle();
        },
      });
    });
}

const last = <T>(list: Asked<T>[]): Asked<T> => {
  const it = list.at(-1);
  if (it === undefined) throw new Error("nothing was asked");
  return it;
};
const show = (change: Partial<HandoffPreview> = {}) =>
  last(previews).answer({ outcome: "preview", ...preview(change) });
const openTasks = (...numbers: number[]) =>
  last(previews).answer({
    outcome: "tasks_open",
    open: numbers.map((number) => task(number, "A task")),
  });
const stage = () => handoff.state().stage;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(Date.UTC(2030, 0, 1));
  previews = [];
  starts = [];
  runs = [];
  sends = [];
  handoff = new Handoff("s", {
    preview: waiting<PreviewHandoff, HandoffPreviewed>(previews),
    confirm: waiting<StartHandoff, HandoffConfirmed>(starts),
    runs: () => Promise.resolve(runs),
    sends: () => Promise.resolve(sends),
  });
});
afterEach(() => vi.useRealTimers());

/** It is on the page, and somebody has pressed Start. */
async function press() {
  handoff.want(WISH);
  await show();
  const started = handoff.start(SIZE, ["old"]);
  return { started, start: last(starts) };
}

// What is shown -----------------------------------------------------------------

test("it asks with what the user wants, and only the last answer counts", async () => {
  handoff.want(WISH);
  expect(stage()).toEqual({ is: "asking" });
  // Where the text is from is nothing that the engine has to know.
  expect(last(previews).params).toEqual({
    session_id: "s",
    tool: "claude",
    brief_source: { kind: "text", text: "Build it." },
    tasks: { kind: "none" },
  });
  const [first] = previews;
  handoff.want({ ...WISH, text: "Build that." });
  expect(previews).toHaveLength(2);
  await show({ preview_id: "second", text: "Build that." });
  await first?.answer({ outcome: "preview", ...preview() });
  expect(handoff.state()).toMatchObject({
    stage: { is: "ready" },
    shown: { preview_id: "second", text: "Build that." },
    news: undefined,
  });
});

test("nothing but spaces is no text, and the engine says what that means", async () => {
  handoff.want({ ...WISH, text: " \n\t" });
  expect(last(previews).params).not.toHaveProperty("brief_source");
  await last(previews).refuse("handoff_empty");
  expect(stage()).toEqual({ is: "refused", code: "handoff_empty" });
});

test("a plan document goes by its id, and a new version of it is told before a start", async () => {
  const inVersion = (version: number, waiting = 0) => ({
    document: { document: { id: "d", version, waiting } },
    text: `Version ${version}`,
  });
  handoff.want({ ...WISH, document: "d" });
  // What the user had there before is not sent, and the engine isn't told of it.
  expect(last(previews).params).toEqual({
    session_id: "s",
    tool: "claude",
    brief_source: { kind: "document", id: "d" },
    tasks: { kind: "none" },
  });
  await show(inVersion(3) as never);
  // Something waits in it since. That is on the page, and no other text.
  handoff.look();
  await show({ ...inVersion(3, 1), preview_id: "p2" } as never);
  expect(handoff.state()).toMatchObject({
    shown: { preview_id: "p2", document: { document: { waiting: 1 } } },
    news: undefined,
  });
  handoff.look();
  await show(inVersion(4) as never);
  expect(handoff.state()).toMatchObject({
    shown: { text: "Version 4" },
    news: { is: "changed", tried: false, before: { text: "Version 3" } },
  });
  // Without it, what was there before is asked for.
  handoff.want(WISH);
  expect(last(previews).params).toMatchObject({
    brief_source: { kind: "text", text: "Build it." },
  });
});

test("the same wish is not asked for twice, unless there was a refusal", async () => {
  handoff.want(WISH);
  handoff.want({ ...WISH });
  await show();
  handoff.want({ ...WISH });
  expect(previews).toHaveLength(1);

  handoff.look();
  await last(previews).refuse("coding_tool_not_found");
  // The user was somewhere else and comes back.
  handoff.want({ ...WISH });
  expect(previews).toHaveLength(3);
  await show();
  expect(stage()).toEqual({ is: "ready" });
});

test("while somebody writes, nothing can be started", async () => {
  handoff.want(WISH);
  await show();
  handoff.rest();
  expect(stage()).toEqual({ is: "idle" });
  expect(await handoff.start(SIZE, [])).toBeUndefined();
  expect(starts).toHaveLength(0);

  // Also when the answer comes only then.
  handoff.want({ ...WISH, text: "Other" });
  handoff.rest();
  await show({ text: "Other" });
  expect(stage()).toEqual({ is: "idle" });
});

test("what changes while the engine looks is asked for again, and not forever", async () => {
  handoff.want(WISH);
  await last(previews).refuse("preview_stale");
  expect(previews).toHaveLength(2);
  await last(previews).refuse("preview_stale");
  await last(previews).refuse("preview_stale");
  expect(previews).toHaveLength(3);
  expect(stage()).toEqual({ is: "refused", code: "preview_stale" });
  // "Look again" has as many tries as the first time.
  handoff.look();
  await last(previews).refuse("preview_stale");
  expect(previews).toHaveLength(5);
  await show();
  expect(stage()).toEqual({ is: "ready" });
});

// What is different by now ----------------------------------------------------------

test("something else is shown with what it was before", async () => {
  handoff.want(WISH);
  await show();
  handoff.changed();
  // What is there can be started until there is another answer.
  expect(stage()).toEqual({ is: "ready" });
  await show({ preview_id: "p2", folder: OTHER_BRANCH });
  expect(handoff.state()).toMatchObject({
    stage: { is: "ready" },
    shown: { preview_id: "p2", folder: { branch: "other" } },
    news: {
      is: "changed",
      tried: false,
      before: { folder: { branch: "main" } },
    },
  });
  // With another change it is still about what the user has looked at.
  handoff.changed();
  await show({ folder: { ...OTHER_BRANCH, branch: "third" } });
  expect(handoff.state().news).toMatchObject({
    before: { folder: { branch: "main" } },
  });
  // And there is nothing to say once it is as it was.
  handoff.changed();
  await show();
  expect(handoff.state().news).toBeUndefined();
});

test("the same once more is no news, and the new one is what gets started", async () => {
  handoff.want(WISH);
  await show();
  const { shown } = handoff.state();
  handoff.changed();
  await show({ preview_id: "p2", expires_in_ms: 5 });
  expect(handoff.state()).toMatchObject({
    news: undefined,
    shown: { ...shown, preview_id: "p2" },
  });
});

test("what the user changed themselves is no news", async () => {
  handoff.want(WISH);
  await show();
  handoff.want({ ...WISH, tool: "codex" });
  await show({ tool: { id: "codex", title: "Codex", version: "1" } });
  expect(handoff.state().news).toBeUndefined();
  // Where it would start isn't what they have changed. Nothing else is named.
  handoff.want({ ...WISH, text: "Build that." });
  await show({ text: "Build that.", folder: OTHER_BRANCH });
  expect(handoff.state().news).toMatchObject({
    is: "changed",
    tried: false,
    before: {
      text: "Build that.",
      tool: { id: "claude" },
      folder: { branch: "main" },
    },
  });
  // They have seen it by the time that they change something again.
  handoff.want(WISH);
  await show({ folder: OTHER_BRANCH });
  expect(handoff.state().news).toBeUndefined();
});

test("nobody is asked while nobody looks", async () => {
  handoff.want(WISH);
  await show();
  handoff.isSeen = () => false;
  handoff.changed();
  expect(previews).toHaveLength(1);
  handoff.isSeen = () => true;
  handoff.lookIfOld();
  expect(previews).toHaveLength(2);
  await show();
  handoff.lookIfOld();
  expect(previews).toHaveLength(2);
});

test("coming back to the window asks only for what is older than that", async () => {
  handoff.want(WISH);
  await show();
  await vi.advanceTimersByTimeAsync(10_000);
  handoff.changed(30_000);
  expect(previews).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(20_000);
  handoff.changed(30_000);
  expect(previews).toHaveLength(2);
});

test("a refusal stays on the page while somebody else does something", async () => {
  handoff.want(WISH);
  await last(previews).refuse("coding_tool_not_found");
  handoff.changed();
  expect(previews).toHaveLength(2);
  expect(stage()).toMatchObject({ is: "refused" });
  await show();
  expect(stage()).toEqual({ is: "ready" });
  // Whoever presses "Look again" has to see that something happens.
  handoff.look();
  await last(previews).refuse("coding_tool_not_found");
  handoff.look();
  expect(stage()).toEqual({ is: "asking" });
});

test("before a preview is over there is another one, and nothing starts", async () => {
  handoff.want(WISH);
  await show();
  await vi.advanceTimersByTimeAsync(30 * 60_000 - 15_001);
  expect(previews).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(1);
  expect(previews).toHaveLength(2);
  await show({ preview_id: "p2" });
  expect(handoff.state().shown?.preview_id).toBe("p2");
  expect(starts).toHaveLength(0);
});

// Open tasks ------------------------------------------------------------------------

test("open tasks are for the user to look at first", async () => {
  handoff.want(WISH);
  await openTasks(1);
  expect(stage()).toMatchObject({ is: "open_tasks", open: [{ number: 1 }] });
  // They were there from the start.
  expect(handoff.state().news).toBeUndefined();
  expect(await handoff.start(SIZE, [])).toBeUndefined();
  // The page with the tasks stays while the engine is asked again.
  handoff.changed();
  expect(stage()).toMatchObject({ is: "open_tasks" });
});

test("tasks that were added are why the page is another one", async () => {
  handoff.want(WISH);
  await show();
  handoff.changed();
  await openTasks(1);
  const news = { is: "added", tried: false, tasks: 1 };
  expect(handoff.state().news).toEqual(news);
  handoff.changed();
  await openTasks(1, 2);
  expect(handoff.state().news).toEqual({ ...news, tasks: 2 });
  // Somebody has finished them, so the text is what it is about again.
  handoff.changed();
  await show();
  expect(handoff.state()).toMatchObject({
    stage: { is: "ready" },
    news: undefined,
  });
});

test("a task that comes right before the click starts nothing and says so", async () => {
  const { started, start } = await press();
  await start.answer({ outcome: "changed", code: "x", what: ["tasks"] });
  expect(await started).toBeUndefined();
  await openTasks(1);
  expect(handoff.state()).toMatchObject({
    stage: { is: "open_tasks" },
    news: { is: "added", tried: true, tasks: 1 },
  });
});

test("when what was said of the tasks is over, they come first again", async () => {
  const over = vi.fn();
  handoff.tasksOver = over;
  const tasks = { kind: "confirmed", confirmation_id: "c" } as const;
  handoff.want({ ...WISH, tasks });
  await show({ tasks: [task(1, "A task")] });
  handoff.changed();
  expect(over).not.toHaveBeenCalled();
  await last(previews).refuse("tasks_changed");
  expect(over).toHaveBeenCalledOnce();
  expect(last(previews).params.tasks).toEqual({ kind: "none" });
  await openTasks(1, 2);
  expect(handoff.state()).toMatchObject({
    stage: { is: "open_tasks" },
    news: { is: "added", tried: false, tasks: 1 },
  });
  // The page asks for the same by then, so there is nothing to look for again.
  const asked = previews.length;
  handoff.want({ ...WISH, tasks: { kind: "none" } });
  expect(previews).toHaveLength(asked);
});

test("a start that fails can take the yes to the tasks with it, and still says why", async () => {
  const tasks = { kind: "confirmed", confirmation_id: "c" } as const;
  handoff.want({ ...WISH, tasks });
  await show({ tasks: [task(1, "A task")] });
  void handoff.start(SIZE, []);
  await last(starts).refuse("terminal_failed");
  await last(previews).refuse("preview_over");
  await openTasks(1);
  expect(handoff.state()).toMatchObject({
    stage: { is: "open_tasks" },
    news: { is: "failed", tried: true, code: "terminal_failed" },
  });
});

// The start -------------------------------------------------------------------------

test("exactly what was shown is started, once", async () => {
  const { started, start } = await press();
  expect(stage()).toEqual({ is: "starting", isSend: false });
  expect(start.params).toEqual({ preview_id: "p1", ...SIZE });
  // A second click, in the moment before the page is drawn again.
  expect(await handoff.start(SIZE, [])).toBeUndefined();
  // Nothing of this takes the page away from under it.
  handoff.want({ ...WISH, text: "Other" });
  handoff.rest();
  handoff.changed();
  const since = { decided: [], open: [], left_out: 0 };
  await start.answer({
    outcome: "started",
    run: build("r"),
    decisions_since: since,
  });
  expect(await started).toMatchObject({ id: "r" });
  expect(stage()).toMatchObject({ is: "started", run: { id: "r" }, since });
  expect([starts, previews].map((it) => it.length)).toEqual([1, 1]);
  // It can be read again until the user has left the page.
  expect(handoff.state().shown?.text).toBe("Build it.");
  handoff.leave();
  expect(handoff.state()).toEqual({
    stage: { is: "idle" },
    shown: undefined,
    news: undefined,
  });
});

test("an answer that is on its way doesn't change what is being started", async () => {
  handoff.want(WISH);
  await show();
  handoff.changed();
  void handoff.start(SIZE, []);
  await show({ preview_id: "late", text: "Something else" });
  expect(handoff.state()).toMatchObject({
    stage: { is: "starting" },
    shown: { preview_id: "p1", text: "Build it." },
  });
  // Nothing came of it, so what that answer said has to be asked for again.
  await last(starts).refuse("no_click");
  expect(previews).toHaveLength(3);
});

test("when something has changed since, it is shown and nothing has started", async () => {
  const { started, start } = await press();
  await start.answer({ outcome: "changed", code: "x", what: ["branch"] });
  expect(await started).toBeUndefined();
  expect(stage()).toEqual({ is: "asking" });
  await show({ preview_id: "p2", folder: OTHER_BRANCH });
  expect(handoff.state()).toMatchObject({
    stage: { is: "ready" },
    shown: { preview_id: "p2" },
    news: {
      is: "changed",
      tried: true,
      parts: ["branch"],
      before: { folder: { branch: "main" } },
    },
  });
  expect(starts).toHaveLength(1);
  // The click came to nothing, also when it is as it was by now.
  handoff.changed();
  await show();
  expect(handoff.state().news).toMatchObject({ tried: true });
});

test("with a build at work there it leads to that one, until it ends", async () => {
  const { start } = await press();
  const running = { run: build("other"), placements: [] };
  await start.answer({ outcome: "build_in_progress", ...running });
  expect(handoff.state().shown?.running).toEqual(running);
  await show({ running });
  expect(stage()).toEqual({ is: "ready" });
  expect(await handoff.start(SIZE, [])).toBeUndefined();
  expect(starts).toHaveLength(1);

  handoff.changed();
  await show();
  expect(handoff.state()).toMatchObject({
    shown: { running: null },
    // The text is the one that they have read, and nothing is in the way now.
    news: undefined,
  });
});

// A tool that is open ------------------------------------------------------------------

/** One is open there, and somebody has pressed Send. */
async function pressSend(how = openTool("r")) {
  handoff.want(WISH);
  await show({ open: how });
  const went = handoff.send(SIZE, ["old"]);
  return { went, start: last(starts) };
}

test("send_to_the_tool_that_runs: it goes to the one that is shown, and that starts none", async () => {
  const told = vi.fn();
  handoff.wasSent = told;
  const { went, start } = await pressSend();
  expect(start.params).toEqual({ preview_id: "p1", send_to: "r", ...SIZE });
  expect(stage()).toEqual({ is: "starting", isSend: true });
  const { send, run } = sent("new");
  const decisions_since = preview().decisions;
  await start.answer({ outcome: "sent", send, run, decisions_since });
  expect(await went).toMatchObject({ send: { id: "new" } });
  expect(stage()).toEqual({
    is: "started",
    run,
    since: decisions_since,
    sentAt: 7,
  });
  expect(told).toHaveBeenCalledWith(
    { send, run, plan_changed: false },
    "Build it.",
  );
});

test("a start names no tool that is open, also when one is", async () => {
  handoff.want(WISH);
  await show({ open: openTool("r") });
  void handoff.start(SIZE, []);
  expect(last(starts).params).toEqual({ preview_id: "p1", ...SIZE });
  expect(stage()).toEqual({ is: "starting", isSend: false });
});

test("nothing is sent to one that asks something, and to none when none is open", async () => {
  for (const open of [
    null,
    openTool("r", { can_send: false, how: "waits", reason: "needs_you" }),
  ]) {
    handoff.rest();
    handoff.want(WISH);
    await show({ open });
    expect(await handoff.send(SIZE, [])).toBeUndefined();
  }
  // Nor before there is anything to see.
  handoff.look();
  handoff.rest();
  expect(await handoff.send(SIZE, [])).toBeUndefined();
  expect(starts).toHaveLength(0);
});

test("what waits is not on this page any more, and who takes it back begins again", async () => {
  const told = vi.fn();
  handoff.wasSent = told;
  const { start } = await pressSend(openTool("r", { how: "waits" }));
  const { send, run } = sent("new", "queued");
  const decisions_since = preview().decisions;
  await start.answer({ outcome: "sent", send, run, decisions_since });
  expect(handoff.state()).toEqual({
    stage: { is: "idle" },
    shown: undefined,
    news: undefined,
  });
  expect(told).toHaveBeenCalledTimes(1);
  // Nothing is looked at meanwhile, whatever happens in the folder.
  handoff.changed();
  handoff.connected();
  expect(previews).toHaveLength(1);
  handoff.want(WISH);
  expect(previews).toHaveLength(2);
});

test("what the tools do is no news, and the page has it at once", async () => {
  handoff.want(WISH);
  await show();
  const next = [
    { open: openTool("r"), running: null },
    { open: openTool("other", { how: "waits" }), running: null },
    { open: null, running: { run: build("r"), placements: [] } },
    { open: null, running: null },
  ];
  for (const [at, now] of next.entries()) {
    handoff.changed();
    await show({ ...now, preview_id: `next${at}` } as never);
    expect(handoff.state()).toMatchObject({
      shown: { ...now, preview_id: `next${at}` },
      news: undefined,
    });
  }
});

test("when it isn't there any more nothing was sent, and that is said", async () => {
  const { went, start } = await pressSend();
  await start.answer({ outcome: "changed", code: "x", what: ["open"] });
  expect(await went).toBeUndefined();
  await show({ preview_id: "p2" });
  expect(handoff.state()).toMatchObject({
    stage: { is: "ready" },
    shown: { preview_id: "p2", open: null },
    news: { is: "changed", tried: true, isSend: true, parts: ["open"] },
  });
});

test("a lost answer to a send is looked up among what was sent", async () => {
  const cases: [HandoffSend[], object][] = [
    [[sent("new"), sent("old")], { is: "started", sentAt: 7 }],
    [[sent("new", "queued")], { is: "idle" }],
    // It is back already, and what is known of it says why.
    [[sent("new", "returned_to_draft"), sent("old")], { is: "asking" }],
    [[sent("old")], { is: "asking" }],
  ];
  for (const [found, then] of cases) {
    handoff.leave();
    handoff.rest();
    const { start } = await pressSend();
    await start.refuse("connection_lost");
    expect(stage()).toEqual({ is: "lost", isSend: true });
    // A build that has begun meanwhile is another matter.
    runs = [build("another")];
    sends = found;
    handoff.connected();
    await settle();
    expect(stage()).toMatchObject(then);
  }
  expect(handoff.state().news).toMatchObject({ is: "lost", isSend: true });
});

test("a click that didn't count leaves everything as it was", async () => {
  for (const code of ["no_click", "size_out_of_range", "too_many_requests"]) {
    const { start } = await press();
    const before = previews.length;
    await start.refuse(code);
    expect(handoff.state()).toMatchObject({
      stage: { is: "ready" },
      shown: { preview_id: "p1" },
      news: { is: "failed", tried: true, code },
    });
    expect(previews).toHaveLength(before);
    handoff.rest();
  }
});

test("after any other refusal there is another preview, and the reason stays", async () => {
  const { start } = await press();
  await start.refuse("preview_over");
  expect(previews).toHaveLength(2);
  await show({ preview_id: "p2", text: "Other" });
  expect(handoff.state()).toMatchObject({
    stage: { is: "ready" },
    news: { is: "failed", tried: true, code: "preview_over" },
  });
  // The next start that comes to nothing says why itself.
  void handoff.start(SIZE, []);
  expect(handoff.state().news).toBeUndefined();
});

// The connection ----------------------------------------------------------------------

test("a lost answer is looked up, and there was a build", async () => {
  const { started, start } = await press();
  await start.refuse("connection_lost");
  expect(await started).toBeUndefined();
  expect(stage()).toEqual({ is: "lost", isSend: false });
  // Until that is known nobody can press Start once more.
  expect(await handoff.start(SIZE, [])).toBeUndefined();
  runs = [build("old"), build("new")];
  sends = [sent("new")];
  handoff.connected();
  await settle();
  expect(stage()).toEqual({
    is: "started",
    run: build("new"),
    since: undefined,
  });
  expect(starts).toHaveLength(1);
});

test("a lost answer is looked up, and there was none", async () => {
  const { start } = await press();
  await start.refuse("connection_lost");
  runs = [build("old")];
  handoff.connected();
  await settle();
  expect(previews).toHaveLength(2);
  await show({ preview_id: "p2" });
  expect(handoff.state()).toMatchObject({
    stage: { is: "ready" },
    news: { is: "lost", tried: true },
  });
  expect(starts).toHaveLength(1);
});

test("after the engine was gone the preview is a new one", async () => {
  handoff.want(WISH);
  await last(previews).refuse("not_connected");
  expect(stage()).toEqual({ is: "asking" });
  handoff.connected();
  expect(previews).toHaveLength(2);
  await show();
  // Another engine doesn't know the previews of the one before.
  handoff.connected();
  expect(stage()).toEqual({ is: "asking" });
  expect(previews).toHaveLength(3);
});

// Deleted for good --------------------------------------------------------------------

test("what was deleted for good is gone from what is shown", async () => {
  handoff.want(WISH);
  await show();
  // It can be in it, so the engine has to say what there is now.
  handoff.forget("another message");
  expect(handoff.state().shown).toBeUndefined();
  expect(previews).toHaveLength(2);
  await show({ text: "Without it" });

  handoff.forget("m");
  expect(handoff.state()).toMatchObject({
    stage: { is: "idle" },
    shown: undefined,
  });
  expect(previews).toHaveLength(2);
});

test("a build is shown with what it was started with, unless that is gone", async () => {
  const { start } = await press();
  await start.answer({ outcome: "started", run: build("r") });
  handoff.forget("another message");
  expect(handoff.state().shown?.text).toBe("Build it.");
  handoff.forget("m");
  expect(handoff.state()).toMatchObject({
    stage: { is: "started" },
    shown: undefined,
  });
});
