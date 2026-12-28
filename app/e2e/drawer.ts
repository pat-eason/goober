// The drawer beside the tabs of a session, for tests: how to get to it, and what
// a person who looks at it or listens to it finds in it.

import { mkdir, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import type { Drawer } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import type { Between } from "./between.ts";
import { Desk } from "./desk.ts";
import { quietShell } from "./terminals.ts";
import { checkout, expect, type Workspace } from "./workspace.ts";

/** Opens and closes it. */
export const TOGGLE = "Alt+Meta+KeyB";

export const drawerOf = (page: Page): Locator =>
  page.getByRole("region", { name: "Files and changes" });
export const buttonOf = (page: Page): Locator =>
  page.getByRole("button", { name: "Files and changes", exact: true });
/** With its keys, which do nothing before the app knows the project's folder. */
export async function toggle(desk: Desk): Promise<void> {
  await expect(buttonOf(desk.page)).toBeVisible();
  await desk.press(TOGGLE);
}
export const edgeOf = (page: Page): Locator =>
  page.getByRole("separator", { name: "Width of files and changes" });
export const widthOf = async (page: Page): Promise<number> =>
  Math.round((await drawerOf(page).boundingBox())?.width ?? 0);

/** One of its tabs. The name can have a number after it. */
export const partOf = (page: Page, name: "Changes" | "Files"): Locator =>
  drawerOf(page).getByRole("tab", { name });
export const changesIn = (page: Page): Locator =>
  drawerOf(page)
    .getByRole("listbox", { name: "Changed files" })
    .getByRole("option");
const filesIn = (page: Page): Locator =>
  drawerOf(page).getByRole("tree", { name: "Files" }).getByRole("treeitem");

/** One of them, by what a screen reader says of it, from the start on. */
const begins = (text: string) => ({
  name: new RegExp(`^${text.replace(/[^\w ]/g, "\\$&")}`),
});
export const changeOf = (page: Page, name: string): Locator =>
  changesIn(page).and(page.getByRole("option", begins(name)));
export const fileOf = (page: Page, name: string): Locator =>
  filesIn(page).and(page.getByRole("treeitem", begins(name)));

/** All of it, one line for each row, with a step for each folder it is in. */
export const saidOf = (rows: Locator): Promise<string[]> =>
  rows.evaluateAll((rows) =>
    rows.map((row) => {
      const said = row.querySelector(".unseen")?.textContent;
      const step = "  ".repeat(Number(row.ariaLevel ?? 1) - 1);
      return step + (said ?? `(${row.textContent})`);
    }),
  );
export const treeIn = (page: Page): Promise<string[]> => saidOf(filesIn(page));

export const storedIn = async (desk: Desk): Promise<Drawer | null> =>
  (await desk.stored()).drawer;

/** Write a file into a folder, and the folders that it needs. */
export async function put(
  folder: string,
  path: string,
  text: string,
): Promise<void> {
  const file = join(folder, path);
  await mkdir(dirname(file), { recursive: true });
  await writeFile(file, text);
}

/** What the engine watches at most, for all of its clients together. */
const WATCHES = 2;

/**
 * How many folders the app has watched. The engine tells nobody, but it has no
 * more than two for everybody, so whoever gets two leaves none for the app.
 * `spare` are projects that the app doesn't show.
 */
export async function watchedByApp(
  ws: Workspace,
  spare: [string, string],
): Promise<number> {
  return ws.scripted(async (engine) => {
    const { seq } = await engine.call("project.get", { id: spare[0] });
    await engine.call("events.subscribe", { since_seq: seq });
    let own = 0;
    for (const id of spare) {
      const { workspace } = await ws.call("project.get", { id });
      try {
        await engine.call("files.watch", { workspace_id: workspace.id });
        own++;
      } catch (error) {
        if (!String(error).includes("watch_limit")) throw error;
      }
    }
    return WATCHES - own;
  });
}

export interface OnBranch {
  desk: Desk;
  /** The folder that Goober made, with a branch of its own. */
  made: string;
  /** The user's own folder of that repository. */
  main: string;
}

/**
 * A session of a project that has a branch and a folder of its own. `before`
 * can put things into the repository first.
 */
export async function onBranch(
  ws: Workspace,
  before: (main: string) => Promise<unknown> = async () => {},
): Promise<OnBranch> {
  await quietShell(ws.goober);
  const { margo } = await ws.onboard();
  const { id: channel } = await ws.call("channel.create", {
    name: "Growth",
    agents: [margo],
  });
  const main = await checkout(ws, "shop");
  await before(main);
  const { repository } = await ws.call("repository.add", { main_path: main });
  const { id: project } = await ws.call("project.create", {
    agent_reading: false,
    channel_id: channel,
    name: "Gift cards",
    workspace: {
      kind: "worktree",
      repository_id: repository.id,
      setup: "run",
    },
  });
  const get = () => ws.call("project.get", { id: project });
  await expect.poll(async () => (await get()).workspace.state).toBe("ready");
  const { path } = (await get()).workspace;
  if (path === null || path === "purged") throw new Error("it has no folder");
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  const desk = new Desk(ws, project, session);
  await desk.show();
  return { desk, made: path.text, main };
}

/** The number of the last event that the app can know of. */
export async function seqOf({ ws, project }: Desk): Promise<number> {
  const outcome = await ws.goober.call("project.get", { id: project });
  return (outcome as { result: { seq: number } }).result.seq;
}

/** Something is up with this folder, or with the project that it belongs to. */
export const changed = (
  seq: number,
  id: string,
): Parameters<Between["tell"]>[0] => ({
  push: "event",
  seq,
  ts: 0,
  actor: "system",
  kind: "workspace.changed",
  entity_type: "workspace",
  entity_id: id,
  data: {},
});
