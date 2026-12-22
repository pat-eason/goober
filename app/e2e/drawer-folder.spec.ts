// The drawer when something is up with the folder of the project, or when macOS
// takes its time to watch it.

import { rename } from "node:fs/promises";
import type { FileList, WorkspaceState } from "@goober/protocol";
import { Between } from "./between.ts";
import { Desk } from "./desk.ts";
import {
  buttonOf,
  changeOf,
  changesIn,
  drawerOf,
  fileOf,
  type OnBranch,
  onBranch,
  partOf,
  put,
  TOGGLE,
  toggle,
} from "./drawer.ts";
import { test as base, expect, toSize, violations } from "./workspace.ts";

/** What stands between the app and the engine in a test that needs it. */
const test = base.extend<{ stand: (made: OnBranch) => Promise<Stand> }>({
  stand: async ({ ws }, use) => {
    const all: Between[] = [];
    await use(async ({ desk }) => {
      const between = await Between.start(ws);
      all.push(between);
      return {
        between,
        desk: new Desk(between.ws, desk.project, desk.session),
      };
    });
    for (const between of all) await between.end();
  },
});
interface Stand {
  between: Between;
  desk: Desk;
}

/** From now on time passes in the page only when the test says so. */
async function stopClock({ page }: Desk): Promise<void> {
  const now = await page.evaluate(() => Date.now());
  await page.clock.pauseAt(now + 60_000);
}

/** So often it has tried to watch, and it knows what came of it. */
async function hasTried({ between, desk }: Stand, times: number) {
  await expect.poll(() => between.asked("files.watch")).toBe(times);
  // The answer to a later question is there, so that to the last try is too. The
  // next pause begins with it, and has to have begun before time passes.
  await desk.page.evaluate(() => window.goober.invoke("engine.ping"));
}

/** The number of the last event that the app can know of. */
async function seqOf({ ws, project }: Desk): Promise<number> {
  const outcome = await ws.goober.call("project.get", { id: project });
  return (outcome as { result: { seq: number } }).result.seq;
}

/** Something is up with this folder, or with the project that it belongs to. */
const changed = (seq: number, id: string): Parameters<Between["tell"]>[0] => ({
  push: "event",
  seq,
  ts: 0,
  actor: "system",
  kind: "workspace.changed",
  entity_type: "workspace",
  entity_id: id,
  data: {},
});

const STATES: readonly WorkspaceState[] = [
  "creating",
  "setup_running",
  "setup_failed",
  "missing",
  "removing",
  "trashed",
  "forgotten",
];

test("drawer_folder_states: each is one sentence, and nothing of the files is there", async ({
  ws,
  stand,
}) => {
  const made = await onBranch(ws);
  await put(made.made, "note.txt", "one\n");
  const { workspace } = await ws.call("project.get", { id: made.desk.project });
  const { between, desk } = await stand(made);
  let state: WorkspaceState = "ready";
  between.changed = (_, result) =>
    JSON.parse(JSON.stringify(result), (_, it) =>
      it?.id === workspace.id && "state" in it ? { ...it, state } : it,
    );
  let seq = await seqOf(desk);
  const { page } = desk;
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await changeOf(page, "note.txt").dblclick();
  const text = page.locator(".view-text");
  await expect(text).toHaveText("one");

  const said = drawerOf(page).locator("[data-workspace]");
  const line = page.locator(".workspace-line");
  for (const now of STATES) {
    state = now;
    between.tell(changed(++seq, workspace.id));
    await expect(said).toHaveAttribute("data-workspace", now);
    await expect(changesIn(page)).toHaveCount(0);
    // The tab of the file says the same, and nothing of what was in it.
    await expect(text).toHaveCount(0);
    const words = await said.getByRole("status").innerText();
    await expect(page.locator(".tab-panel [data-workspace]")).toContainText(
      words,
    );
    await expect(drawerOf(page)).not.toContainText(/this session/i);
    await expect(
      said.getByRole("link", { name: "See what you can do" }),
    ).toHaveAttribute("href", `#/projects/project/${desk.project}/page`);
    // These are the words that it has everywhere else.
    await between.ws.open("projects", "project", desk.project, "settings");
    await expect(line).toHaveText(words);
    await desk.show();
  }
  expect(await violations(page)).toEqual([]);

  state = "ready";
  between.tell(changed(++seq, workspace.id));
  await expect(changeOf(page, "note.txt")).toBeVisible();
  await expect(text).toHaveText("one");
});

test("files_marks_come_later: git was too slow, and nothing changes in the folder", async ({
  ws,
  stand,
}) => {
  const made = await onBranch(ws);
  await put(made.made, "page.txt", "another\n");
  const { between, desk } = await stand(made);
  let isBusy = true;
  between.changed = (method, result) => {
    if (method !== "files.list" || !isBusy) return result;
    const { entries, ...list } = result as FileList;
    const unmarked = entries.map((entry) => ({ ...entry, mark: null }));
    return { ...list, entries: unmarked, marks: "unknown" };
  };
  const { page } = desk;
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await partOf(page, "Files").click();
  const note = drawerOf(page).getByText("Git couldn't say what has changed");
  await expect(note).toBeVisible();
  await expect(fileOf(page, "page.txt, Changed")).toHaveCount(0);
  // It is told of changes by now, and has looked once more because of that. So
  // from here on only time can bring the marks.
  await hasTried({ between, desk }, 1);
  await expect.poll(() => between.asked("files.list")).toBeGreaterThan(1);
  await page.evaluate(() => window.goober.invoke("engine.ping"));

  isBusy = false;
  await expect(fileOf(page, "page.txt, Changed")).toBeVisible();
  await expect(note).toHaveCount(0);
});

test("drawer_folder_states: a folder that is moved away in Finder, and back", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "note.txt", "one\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "note.txt").dblclick();
  await expect(page.locator(".view-text")).toHaveText("one");

  // Nobody has to look for it. What was there isn't shown as if it still was.
  await rename(made, `${made}-away`);
  await expect(drawerOf(page)).toContainText(
    "This project's folder isn't where it was.",
  );
  await expect(changesIn(page)).toHaveCount(0);
  await expect(page.locator(".view-text")).toHaveCount(0);
  // The parts have nothing to show, so there is nothing to choose.
  await expect(partOf(page, "Files")).toHaveCount(0);
  await desk.shows("Payment step, Session [note.txt, File]");

  // The page of the project has what can be done about it.
  await drawerOf(page)
    .getByRole("link", { name: "See what you can do" })
    .click();
  await expect(page.locator(".workspace-panel")).toContainText(
    "This workspace's folder is gone",
  );
  await desk.show();

  // Whoever has put it back comes to the window from Finder.
  await rename(`${made}-away`, made);
  await expect(drawerOf(page)).toContainText("isn't where it was");
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(changeOf(page, "note.txt")).toBeVisible();
  await expect(page.locator(".view-text")).toHaveText("one");
});

test("drawer_folder_states: a project without a folder has nothing to open", async ({
  ws,
  stand,
}) => {
  const { between, desk } = await stand(await onBranch(ws));
  const { page } = desk;
  let seq = await seqOf(desk);
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await expect(drawerOf(page)).toBeVisible();

  between.changed = (method, result) =>
    method === "workspace.folders" ? [] : result;
  between.tell(changed(++seq, desk.project));
  await expect(buttonOf(page)).toHaveCount(0);
  await expect(drawerOf(page)).toHaveCount(0);
  await desk.press(TOGGLE);
  await desk.shows("[Payment step, Session]");
  await expect(drawerOf(page)).toHaveCount(0);

  between.changed = (_, result) => result;
  between.tell(changed(++seq, desk.project));
  await expect(drawerOf(page)).toBeVisible();
});

test("old_is_never_fresh: what is from before says so, or isn't there", async ({
  ws,
  stand,
}) => {
  const made = await onBranch(ws);
  await put(made.made, "note.txt", "one\n");
  const { between, desk } = await stand(made);
  const { page } = desk;
  let problem: string | undefined;
  const asks = ["workspace.changes", "files.list", "files.diff"];
  between.instead = (method) =>
    problem !== undefined && asks.includes(method)
      ? { error: problem }
      : undefined;
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await changeOf(page, "note.txt").click();
  const text = page.locator(".view-text");
  await expect(text).toHaveText("one");
  const inDrawer = drawerOf(page).getByRole("status");
  const inTab = page.locator(".view").getByRole("status");
  const before = "Below is how it was before.";

  // It took too long. What is there can still be right, and nobody knows.
  problem = "diff_timeout";
  await put(made.made, "note.txt", "two\n");
  await expect(inDrawer).toContainText(before);
  await expect(inTab).toContainText(before);
  await expect(changeOf(page, "note.txt")).toBeVisible();
  await expect(text).toHaveText("one");
  expect(await violations(page)).toEqual([]);
  problem = "files_timeout";
  await partOf(page, "Files").click();
  // Of the tree there is nothing from before.
  await expect(inDrawer).toContainText("Reading this folder took too long.");
  await expect(inDrawer).not.toContainText(before);

  // Asked again, all of it is new, and says nothing more.
  problem = undefined;
  await drawerOf(page).getByRole("button", { name: "Try again" }).click();
  await expect(fileOf(page, "note.txt")).toBeVisible();
  await partOf(page, "Changes").click();
  await page
    .locator(".view")
    .getByRole("button", { name: "Try again" })
    .click();
  await expect(text).toHaveText("two");
  await expect(inDrawer).toHaveCount(0);
  await expect(inTab).toHaveCount(0);

  // This says that it was the wrong folder to ask. So nothing of it is shown.
  problem = "workspace_git_changed";
  await put(made.made, "note.txt", "three\n");
  await expect(inDrawer).toContainText("lead to another repository now");
  await expect(changesIn(page)).toHaveCount(0);
  await expect(text).toHaveCount(0);
});

const QUIET = "Not watching this folder yet. Trying again.";
/** None of these has anything to do with it. */
const WRONG = /drive|disk|broken|fail|error/i;

test("watch_retry_quietly: what is there stays, and it catches up by itself", async ({
  ws,
  stand,
}) => {
  const made = await onBranch(ws);
  await put(made.made, "note.txt", "one\n");
  const { between, desk } = await stand(made);
  const { page } = desk;
  let fails = 3;
  between.instead = (method) =>
    method === "files.watch" && fails-- > 0
      ? { error: "files_timeout" }
      : undefined;
  const tries = () => between.asked("files.watch");
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await page.clock.install();
  await stopClock(desk);
  await toggle(desk);
  await expect(changesIn(page)).toHaveCount(1);
  await hasTried({ between, desk }, 1);
  await page.clock.runFor(1_000);
  await hasTried({ between, desk }, 2);
  // Nobody tells the app about this one, because nobody watches yet.
  await put(made.made, "late.txt", "two\n");
  await page.clock.runFor(2_000);
  await hasTried({ between, desk }, 3);
  await expect(changesIn(page)).toHaveCount(1);
  await expect(drawerOf(page)).not.toContainText(QUIET);
  await expect(drawerOf(page)).not.toContainText(WRONG);

  await page.clock.runFor(4_000);
  await hasTried({ between, desk }, 4);
  // From here on it follows. Nothing else can have told it.
  await page.clock.resume();
  await expect(changesIn(page)).toHaveCount(2);
  await put(made.made, "later.txt", "three\n");
  await expect(changesIn(page)).toHaveCount(3);
  await expect(drawerOf(page)).not.toContainText(QUIET);
  expect(tries()).toBe(4);
});

test("watch_retry_quietly: after a while one quiet line says so, with a way to try now", async ({
  ws,
  stand,
}) => {
  const made = await onBranch(ws);
  await put(made.made, "note.txt", "one\n");
  const { between, desk } = await stand(made);
  const { page } = desk;
  let isSlow = true;
  between.instead = (method) =>
    method === "files.watch" && isSlow ? { error: "files_timeout" } : undefined;
  const tries = () => between.asked("files.watch");
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await page.clock.install();
  await stopClock(desk);
  await toggle(desk);
  await expect(changesIn(page)).toHaveCount(1);
  await hasTried({ between, desk }, 1);
  const passes = async (seconds: number, count: number) => {
    await page.clock.runFor(seconds * 1_000);
    await hasTried({ between, desk }, count);
  };
  await passes(1, 2);
  await passes(2, 3);
  await passes(2, 3);
  // As a screen reader has it, after 5 seconds and after 15.
  const heard = () => drawerOf(page).ariaSnapshot();
  const before = await heard();
  expect(before).toContain("note.txt");
  expect(before).not.toContain(QUIET);
  expect(before).not.toMatch(WRONG);
  await passes(2, 4);
  await passes(8, 5);
  await expect(drawerOf(page)).toContainText(QUIET);
  const after = await heard();
  expect(after).toContain("note.txt");
  expect(after).toContain(QUIET);
  expect(after).not.toMatch(WRONG);

  // The files are read all the same, and the tree has nothing against it.
  await partOf(page, "Files").click();
  await expect(fileOf(page, "note.txt")).toBeVisible();
  await expect(drawerOf(page)).toContainText(QUIET);
  await passes(16, 6);
  // This can't be found while time stands still.
  await page.clock.resume();
  expect(await violations(page)).toEqual([]);
  await stopClock(desk);

  // It does so at once, and then all of it is as if nothing had been.
  isSlow = false;
  await put(made.made, "late.txt", "two\n");
  await drawerOf(page).getByRole("button", { name: "Try now" }).click();
  await expect(drawerOf(page)).not.toContainText(QUIET);
  const last = tries();
  await page.clock.runFor(40_000);
  await expect(fileOf(page, "late.txt")).toBeVisible();
  expect(tries()).toBe(last);
});
