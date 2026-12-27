// What macOS is asked to show while the user is in another app, and the number on
// the Dock. What shows a notification is replaced in the app under test, so nothing
// comes up on the Mac of whoever runs this.

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { quietShell } from "./terminals.ts";
import { installTool, startRun, TOOL } from "./tools.ts";
import {
  askDecision,
  countOn,
  deskAway,
  headingOn as heading,
  itemOn,
  toastOn as toast,
} from "./waiting.ts";
import { checkout, expect, test, type Workspace } from "./workspace.ts";

const CANARY = "curl canary-host/canary-path";

interface Shown {
  title: string;
  body: string;
  silent: boolean;
  isClosed: boolean;
}

/** From now on what would be shown is kept in the app, and nobody sees it. */
const replace = (ws: Workspace) =>
  ws.goober.app.evaluate(({ Notification }) => {
    const all: Electron.Notification[] = [];
    const closed = new Set<Electron.Notification>();
    Object.assign(globalThis, { shown: { all, closed } });
    Notification.prototype.show = function () {
      all.push(this);
    };
    Notification.prototype.close = function () {
      closed.add(this);
    };
    process.env.GOOBER_NOTIFICATIONS = "replaced";
  });

type Kept = {
  shown: {
    all: Electron.Notification[];
    closed: Set<Electron.Notification>;
  };
};

const shown = (ws: Workspace): Promise<Shown[]> =>
  ws.goober.app.evaluate(() => {
    const { all, closed } = (globalThis as unknown as Kept).shown;
    return all.map((each) => ({
      title: each.title,
      body: each.body,
      silent: each.silent,
      isClosed: closed.has(each),
    }));
  });

/** What macOS would say of the one that was shown last. */
const happens = (ws: Workspace, event: "click" | "failed") =>
  ws.goober.app.evaluate((_electron, event) => {
    const { all } = (globalThis as unknown as Kept).shown;
    all.at(-1)?.emit(event as "click", {} as Electron.Event);
  }, event);

/** Whether a window of the app has the keyboard. The one of a test never does. */
const front = (ws: Workspace, isInFront: boolean) =>
  ws.goober.app.evaluate(({ app, BrowserWindow }, isInFront) => {
    const [window] = BrowserWindow.getAllWindows();
    BrowserWindow.getFocusedWindow = () => (isInFront ? window : null) ?? null;
    if (isInFront) app.emit("browser-window-focus", {}, window);
  }, isInFront);

const badge = (ws: Workspace) =>
  ws.goober.app.evaluate(({ app, BrowserWindow }) => [
    app.dock?.getBadge(),
    ...BrowserWindow.getAllWindows().map((window) => window.getTitle()),
  ]);

const isInRun = (page: Page) =>
  expect(
    page.getByRole("tab", { name: `${TOOL}, Coding agent, waiting for you` }),
  ).toHaveAttribute("aria-selected", "true");

test("notify_once: a tool that asks, without a word of what it asks, and a click leads to it", async ({
  ws,
}) => {
  await replace(ws);
  const desk = await deskAway(ws);
  await ws.open("settings", "notifications");
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks(CANARY);
  await expect.poll(() => shown(ws)).toHaveLength(1);
  expect(await shown(ws)).toEqual([
    {
      title: "Claude Code waits for your answer",
      body: "checkout",
      silent: true,
      isClosed: false,
    },
  ]);
  await expect.poll(() => badge(ws)).toEqual(["1", "Goober, 1 waiting"]);
  await happens(ws, "click");
  await isInRun(desk.page);
  expect(await run.state()).toBe("needs_you");

  // Once it was answered in the terminal it is gone from the Mac as well.
  await run.answered();
  await expect.poll(async () => (await shown(ws))[0]?.isClosed).toBe(true);
  await expect.poll(() => badge(ws)).toEqual(["", "Goober"]);
  expect(await shown(ws)).toHaveLength(1);

  // Nothing of it was written down by the app.
  await ws.goober.close();
  const profile = join(ws.goober.dir, "app");
  for (const entry of await readdir(profile, {
    recursive: true,
    withFileTypes: true,
  }))
    if (entry.isFile()) {
      const path = join(entry.parentPath, entry.name);
      expect((await readFile(path)).includes("canary"), path).toBe(false);
    }
});

test("notify_coalesce: what comes within five seconds is in one, and a switch leaves its own out", async ({
  ws,
}) => {
  await replace(ws);
  const desk = await deskAway(ws);
  await ws.call("settings.set", { key: "notify.done", value: false });
  await ws.call("settings.set", { key: "notify.sound", value: true });
  const all = [];
  for (let at = 0; at < 4; at++) all.push(await startRun(ws, desk.project));
  for (const run of all) await run.works();
  const [first, second, third, last] = all;
  await first?.asks(CANARY);
  await expect.poll(() => shown(ws)).toHaveLength(1);
  await second?.asks(CANARY);
  await third?.asks(CANARY);
  await last?.fire("Stop", { background_tasks: [], session_crons: [] });
  await expect.poll(() => shown(ws)).toHaveLength(2);
  expect((await shown(ws)).map(({ title, silent }) => [title, silent])).toEqual(
    [
      ["Claude Code waits for your answer", false],
      ["2 things wait for you", false],
    ],
  );
  await expect.poll(async () => (await badge(ws))[0]).toBe("4");
});

test("notify_not_in_front: in front of Goober nothing comes, and what was there goes", async ({
  ws,
}) => {
  await replace(ws);
  const desk = await deskAway(ws);
  await askDecision(ws, desk.session, "Which color?");
  await expect.poll(() => shown(ws)).toMatchObject([{ isClosed: false }]);
  await front(ws, true);
  await expect.poll(() => shown(ws)).toMatchObject([{ isClosed: true }]);
  await askDecision(ws, desk.session, "Which size?");
  // What sends them has heard of it as well.
  await expect.poll(async () => (await badge(ws))[0]).toBe("2");
  await front(ws, false);
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks(CANARY);
  await expect.poll(() => shown(ws)).toHaveLength(2);
  // Only the last one, and not what the user has seen the number of.
  expect((await shown(ws))[1]?.title).toBe("Claude Code waits for your answer");
});

test("notify_without_window: it comes with no window open, and the click opens one there", async ({
  ws,
}) => {
  await replace(ws);
  const desk = await deskAway(ws);
  await desk.page.close();
  await askDecision(ws, desk.session, "Which color?");
  await expect.poll(() => shown(ws)).toHaveLength(1);
  const opened = ws.goober.app.waitForEvent("window");
  await happens(ws, "click");
  const page = await opened;
  await expect(heading(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toBeFocused();
});

test("notification_failed: the window says that macOS shows none, and where that is set", async ({
  ws,
}) => {
  await replace(ws);
  const desk = await deskAway(ws);
  await askDecision(ws, desk.session, "Which color?");
  await expect.poll(() => shown(ws)).toHaveLength(1);
  await happens(ws, "failed");
  await expect(toast(desk.page)).toContainText(
    "macOS doesn't show Goober's notifications.",
  );
});

test("next_without_tab: a tool that has no tab gets one, also in a project without a session", async ({
  ws,
}) => {
  await replace(ws);
  await quietShell(ws.goober);
  await installTool(ws);
  const channel = await ws.call("channel.create", { name: "Work" });
  const main_path = await checkout(ws, "shop");
  const { repository } = await ws.call("repository.add", { main_path });
  const { id } = await ws.call("project.create", {
    channel_id: channel.id,
    name: "Refunds",
    workspace: {
      kind: "worktree",
      repository_id: repository.id,
      setup: "skip",
    },
  });
  const run = await startRun(ws, id);
  await run.works();
  await run.asks(CANARY);
  await expect.poll(() => shown(ws)).toHaveLength(1);
  await happens(ws, "click");
  await isInRun(ws.page);
});

test("badge_equals_inbox_count: also right after the app has started, and then without news", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  await askDecision(ws, desk.session, "Which color?");
  await askDecision(ws, desk.session, "Which size?");
  await expect.poll(async () => (await badge(ws))[0]).toBe("2");
  await ws.goober.close();
  await ws.launch();
  await replace(ws);
  await expect.poll(async () => (await badge(ws))[0]).toBe("2");
  await expect(countOn(ws.page)).toHaveText("2 waiting");
  expect(await shown(ws)).toEqual([]);
});
