// What a session says of itself where it isn't on display: on its row in the
// sidebar and on its row on Home, both by the same rule as its tabs. And what the
// status bar keeps when the window gets narrow. With stand-ins for the coding
// tools. What the tabs themselves say is in workarea-marks.spec.ts.

import type { Locator, Page } from "@playwright/test";
import { Desk, sideBySide, stacksIn } from "./desk.ts";
import { quietShell } from "./terminals.ts";
import { installTool, startRun, TOOL } from "./tools.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** Nothing that was said last may be on a row. */
const CANARY = "canary-last-words-3e90";

const inSidebar = (page: Page, name: string) =>
  page.locator(".tree-session", { hasText: name });
/** The line of a project. */
const onHome = (page: Page, name: string) =>
  page.locator(".home-work .work-line", { hasText: name });

/** From here on an agent asks before it answers. */
const askFirst = (ws: Workspace) =>
  ws.call("limits.set", { burst_ask: { micro_usd: 1 } });

/** Give a program its tab in a session that nobody looks at. */
async function bring(
  desk: Desk,
  kind: "terminal" | "coding_run",
  ref: string,
): Promise<void> {
  const { layout, version } = await desk.stored();
  await desk.ws.call("work_layout.take", {
    kind,
    ref,
    place: desk.place,
    stack: stacksIn(layout)[0]?.id as string,
    base_version: version,
  });
}

const cat = async (ws: Workspace, project_id: string): Promise<string> => {
  const size = { cols: 80, rows: 24 };
  const params = { project_id, argv: ["/bin/cat"], ...size };
  return (await ws.call("terminal.spawn", params)).id;
};

/**
 * The mark of a row and its words, or nothing at all. Both at one moment: what an
 * agent does can be over between two looks.
 */
const stateOf = (row: Locator, words: string): Promise<string | undefined> =>
  row.evaluateAll((rows, words) => {
    const mark = rows[0]?.querySelector(".tab-mark");
    const said = rows[0]?.querySelector(words)?.textContent;
    if (!mark && !said) return undefined;
    return `${mark?.getAttribute("data-state") ?? "no mark"}${said}`;
  }, words);
/** With what a screen reader says. */
const stateIn = (page: Page, name: string) =>
  stateOf(inSidebar(page, name), ".row-state .unseen");
const stateOnHome = (page: Page, name: string) =>
  stateOf(onHome(page, name), ".work-words");

test("a session where a message was left says so on its row, until it is sent", async ({
  ws,
}) => {
  const { session, project } = await ws.talk();
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "Receipts",
  });
  await ws.open("projects", "session", session);
  const { page } = ws;
  const row = page.locator(`.tree-session[href$="${session}"]`);
  const mark = row.locator(".tree-written");
  const field = page.locator(".composer textarea");
  await field.fill("Half a sentence");
  // It is in front of the user, so there is nothing to say.
  await expect(row).toHaveAttribute("aria-current", "page");
  await expect(mark).toHaveCount(0);
  const { x, width } = (await row.boundingBox()) as {
    x: number;
    width: number;
  };

  await ws.open("projects", "session", other);
  await expect(mark).toBeVisible();
  await expect(row).toHaveAccessibleName(
    /, with a message that is not sent yet$/,
  );
  expect(await row.boundingBox()).toMatchObject({ x, width });
  expect(await violations(page)).toEqual([]);
  // It is still there after the app was quit.
  await ws.restart();
  await ws.open("projects", "session", other);
  const again = ws.page.locator(`.tree-session[href$="${session}"]`);
  await expect(again.locator(".tree-written")).toBeVisible();

  // What goes on there comes first, and there is one mark at most.
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["Well"], open: true }]);
  await ws.call("session.send_message", { session_id: session, text: "Go on" });
  await expect(again.locator(".tab-mark")).toBeVisible();
  await expect(again.locator(".tree-written")).toHaveCount(0);
  await ws.more({ text: ["."] });
  await expect(again.locator(".tree-written")).toBeVisible();
  await again.click();
  await ws.script([{ text: ["Yes."] }]);
  // The field of the session before can still be there for a moment.
  const its = ws.page.locator(".composer textarea");
  await expect(its).toHaveValue("Half a sentence");
  await its.press("Enter");
  await ws.open("projects", "session", other);
  await ws.quiet(session);
  await expect(again.locator(".tree-written")).toHaveCount(0);
});

test("sidebar_marks: what runs in a session and what waits there is on its row, unopened", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const other = await desk.another("Receipts");
  const row = inSidebar(page, "Receipts");
  await expect(row).toHaveAccessibleName("Receipts");
  const says = (words: string | undefined) =>
    expect.poll(() => stateIn(page, "Receipts")).toBe(words);

  await bring(other, "terminal", await cat(ws, desk.project));
  await says("no mark, a terminal is running");
  const run = await startRun(ws, desk.project);
  await bring(other, "coding_run", run.id);
  await run.works();
  await says("works, a coding agent is at work");
  await expect(row.locator("[data-waiting]")).toHaveCount(0);

  await run.asks(CANARY);
  await says("waits, waits for your answer");
  // The words are there for the ears and for whoever rests the pointer on it.
  await expect(row).toHaveAccessibleName(/^Receipts ?, waits for your answer$/);
  await expect(row.locator(".row-state")).toHaveAttribute(
    "title",
    "Waits for your answer",
  );
  const amber = await row.locator(".tab-mark").evaluate((mark) => {
    const probe = document.createElement("i");
    probe.style.color = "var(--color-waiting)";
    mark.append(probe);
    const { color } = getComputedStyle(probe);
    probe.remove();
    return [color, getComputedStyle(mark).backgroundColor];
  });
  expect(amber[1]).toBe(amber[0]);
  // Rows stand still. What moves is a tab.
  const moving = await row.evaluate(
    (row) => row.getAnimations({ subtree: true }).length,
  );
  expect(moving).toBe(0);
  expect(await violations(page)).toEqual([]);
  await expect(page.locator(".sidebar")).not.toContainText(CANARY);
  // Nothing was opened for it, and nothing in front has changed.
  await desk.shows("[Payment step, Session]");
  expect(await stateIn(page, "Payment step")).toBeUndefined();

  await run.answered();
  await says("works, a coding agent is at work");
  await run.ends();
  await says("no mark, a terminal is running");
});

test("sidebar_marks_in_one_column: what works, what waits, and with the pointer on a row", async ({
  ws,
}) => {
  await quietShell(ws.goober);
  await installTool(ws);
  const { session, project } = await ws.answered();
  const { page } = ws;
  const desk = new Desk(ws, project, session);
  // One is in a session and one has no tab yet, which its project says.
  const [seen, waits] = [
    await startRun(ws, project),
    await startRun(ws, project),
  ];
  await bring(desk, "coding_run", seen.id);
  await seen.works();
  await waits.works();
  const line = page.locator(".tree-line:not(.tree-head)");
  /** How far the middle of each mark is from the right side of its row. */
  const places = () =>
    page.locator(".tree").evaluate((tree) =>
      [...tree.querySelectorAll(".tree-line, .tree-session")].flatMap((row) =>
        [...row.querySelectorAll(".tab-mark, .waiting-state")].flatMap(
          (mark) => {
            const { left, width } = mark.getBoundingClientRect();
            const { right } = row.getBoundingClientRect();
            return width > 0 ? [Math.floor(right - left - width / 2)] : [];
          },
        ),
      ),
    );
  await expect(line.locator('.tab-mark[data-state="works"]')).toBeVisible();
  await expect.poll(places).toEqual([13, 13]);
  // The button that comes in has a place of its own.
  await line.hover();
  expect(await places()).toEqual([13, 13]);
  await waits.asks();
  await expect(line.locator(".tree-waiting")).toBeVisible();
  expect(await places()).toEqual([13, 13]);
});

test("sidebar_waiting_same_rule: the row counts the tabs that wait, and no others", async ({
  ws,
}) => {
  await quietShell(ws.goober);
  await installTool(ws);
  const { session, project } = await ws.answered();
  const { page } = ws;
  const desk = new Desk(ws, project, session);
  const { messages } = await ws.quiet(session);
  const { id: thread } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages.at(-1)?.id as string,
    title: "Refunds",
  });
  await sideBySide(ws, session, thread);
  await desk.shows("[Payment step, Session] | [Refunds, Thread]");
  const waiting = async (): Promise<string[]> => {
    const all = await ws.call("work_layout.marks", { project_id: project });
    const here = all.find(
      ({ place }) => place !== null && place !== "home" && "session" in place,
    );
    return (here?.tabs ?? [])
      .filter((mark) => "waiting" in mark)
      .map(({ kind }) => kind)
      .sort();
  };
  const says = (words: string | undefined) =>
    expect.poll(() => stateIn(page, "Payment step")).toBe(words);
  const number = inSidebar(page, "Payment step").locator(
    '.row-state [aria-hidden="true"]:not(.tab-mark)',
  );

  // What is asked in a thread is on the tab of that thread and not on the other.
  await askFirst(ws);
  await ws.call("session.send_message", {
    session_id: session,
    thread_id: thread,
    text: CANARY,
  });
  await desk.shows(
    "[Payment step, Session] | [Refunds, Thread, waiting for you]",
  );
  await says("waits, waits for your answer");
  await expect(number).toHaveCount(0);
  expect(await waiting()).toEqual(["thread"]);

  // A coding agent has a tab of its own, and the row counts both.
  const run = await startRun(ws, project);
  await bring(desk, "coding_run", run.id);
  await run.works();
  await run.asks();
  await desk.shows(
    `Payment step, Session [${TOOL}, Coding agent, waiting for you] | [Refunds, Thread, waiting for you]`,
  );
  await says("waits, 2 things wait for your answer");
  await expect(number).toHaveText("2");
  expect(await waiting()).toEqual(["coding_run", "thread"]);

  // Each is over by itself.
  const held = await ws.call("message.list", {
    session_id: session,
    thread_id: thread,
  });
  await ws.call("burst.stop", { id: held.burst?.id as string });
  await says("waits, waits for your answer");
  await expect(number).toHaveCount(0);
  expect(await waiting()).toEqual(["coding_run"]);
  await run.answered();
  await says("works, a coding agent is at work");
  expect(await waiting()).toEqual([]);
});

test("sidebar_marks: a session without a row of its own waits on the row for the rest", async ({
  ws,
}) => {
  const { session, project } = await ws.answered();
  const { page } = ws;
  for (let at = 1; at <= 9; at++)
    await ws.call("session.create", {
      project_id: project,
      title: `Newer ${at}`,
    });
  await ws.open("home");
  const more = page.locator(".tree-session.soft");
  await expect(more).toHaveAccessibleName("2 more");
  await expect(inSidebar(page, "Payment step")).toHaveCount(0);
  await askFirst(ws);
  await ws.call("session.send_message", { session_id: session, text: "Hm?" });
  await expect(more).toHaveAccessibleName(
    /^2 more ?, one waits for your answer$/,
  );
  await expect(more.locator("[data-waiting]")).toHaveCount(1);
});

test("home_rows_state: Home and the sidebar tell of the same, and nothing of what was said", async ({
  ws,
}) => {
  await installTool(ws);
  // Without a title it is called by how it began, and by nothing after that.
  const { project, margo } = await ws.answered();
  const { page } = ws;
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    agents: [margo],
  });
  await ws.script([{ text: ["It is."] }, { text: [CANARY] }]);
  for (const text of ["Is the receipt right?", CANARY]) {
    await ws.call("session.send_message", { session_id: session, text });
    await ws.quiet(session);
  }
  await ws.open("home");
  const name = "Is the receipt right?";
  await expect(onHome(page, "checkout")).toBeVisible();
  const both = async () => [
    await stateIn(page, name),
    await stateOnHome(page, "checkout"),
  ];
  const say = (inSidebar?: string, onHome?: string) =>
    expect.poll(both).toEqual([inSidebar, onHome]);
  await say();

  // An agent writes, and doesn't come to an end by itself.
  await ws.script([{ text: ["One"], open: true }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: CANARY,
  });
  await say("works, an agent is writing", "worksAn agent is writing");
  const { burst } = await ws.call("message.list", { session_id: session });
  await ws.call("burst.stop", { id: burst?.id as string });
  await say();

  const desk = new Desk(ws, project, session);
  const run = await startRun(ws, project);
  await bring(desk, "coding_run", run.id);
  await run.works();
  await say("works, a coding agent is at work", "worksClaude Code: at work");
  await run.asks(CANARY);
  await say(
    "waits, waits for your answer",
    "waitsClaude Code: asking you something",
  );
  await askFirst(ws);
  await ws.call("session.send_message", {
    session_id: session,
    text: CANARY,
  });
  await say(
    "waits, 2 things wait for your answer",
    "waitsClaude Code waits for your answer",
  );
  // It is one mark in each, and the other session has none. Home has one more
  // beside the number of all that waits, which isn't about a project.
  await expect(page.locator(".home-work [data-waiting]")).toHaveCount(1);
  await expect(page.locator(".waiting-came [data-waiting]")).toHaveCount(1);
  await expect(page.locator(".sidebar [data-waiting]")).toHaveCount(1);
  expect(await violations(page)).toEqual([]);

  await expect(page.locator(".sidebar")).toContainText(name);
  const all = await page.evaluate(() => document.body.outerHTML);
  expect(all).not.toContain(CANARY);
});

test("status_bar_today_stays: in full at every width, and other things make room", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  const today = page.locator(".today");
  await expect(today).toHaveText(/^Today\$\d+\.\d\d of \$10\.00$/);
  // The app has neither of them yet. They get their room from the same rules.
  const long = `/work/${"a-folder-with-a-name/".repeat(9)}checkout`;
  await page.evaluate((long) => {
    const path = document.createElement("span");
    path.className = "status-path";
    const text = document.createElement("bdi");
    text.textContent = long;
    path.append(text);
    document.querySelector(".status-bar .connection")?.after(path);
    const plan = document.createElement("span");
    plan.className = "plan-meter";
    plan.textContent = "Plan: 40% of this week";
    document.querySelector(".status-bar .meters")?.prepend(plan);
  }, long);
  const path = page.locator(".status-path");
  const plan = page.locator(".plan-meter");
  /** Whether the first and the last character of it are seen. */
  const ends = () =>
    path.evaluate((path) => {
      const box = path.getBoundingClientRect();
      const text = path.querySelector("bdi")?.firstChild as Text;
      const isSeen = (at: number) => {
        const range = document.createRange();
        range.setStart(text, at);
        range.setEnd(text, at + 1);
        const { left, right } = range.getBoundingClientRect();
        return left >= box.left - 1 && right <= box.right + 1;
      };
      return [isSeen(0), isSeen(text.length - 1)];
    });
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
    [480, 600],
  ] as const) {
    await toSize(ws, width, height);
    const cut = await today.evaluate((today) => {
      const { left, right } = today.getBoundingClientRect();
      const bar = today.closest(".status-bar") as HTMLElement;
      const at = bar.getBoundingClientRect();
      const isWhole = [...today.querySelectorAll("*"), today].every(
        (part) => part.scrollWidth <= part.clientWidth + 1 || !part.clientWidth,
      );
      const isInside = left >= at.left && right <= at.right;
      return { isWhole, isInside, tooWide: bar.scrollWidth - bar.clientWidth };
    });
    expect(cut, `${width}`).toEqual({
      isWhole: true,
      isInside: true,
      tooWide: 0,
    });
    await expect(plan).toBeVisible({ visible: width > 1100 });
    // Its end says which folder it is, so that is what stays.
    expect(await ends(), `${width}`).toEqual([false, true]);
  }
});
