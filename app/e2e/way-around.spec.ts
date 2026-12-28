// Getting from one piece of work to the next: the menu of each row in the sidebar,
// and the keys for sessions and tabs. With stand-ins for the coding tools.

import { existsSync } from "node:fs";
import type { Locator } from "@playwright/test";
import { Desk } from "./desk.ts";
import { Run, TOOL } from "./tools.ts";
import { chooseInMenu } from "./waiting.ts";
import {
  checkout,
  expect,
  expectReachable,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const SESSION = "Payment step, Session";
const hash = (ws: Workspace) => ws.page.evaluate(() => location.hash);
const project = (ws: Workspace, name: string) =>
  ws.page.locator(".tree-line", { hasText: name });
const session = (ws: Workspace, name: string) =>
  ws.page.locator(".tree-own", { hasText: name });
const entries = (desk: Desk) => desk.menu.getByRole("menuitem");
const entry = (desk: Desk, name: string) =>
  desk.menu.getByRole("menuitem", { name, exact: true });
const selected = (ws: Workspace) =>
  ws.page.evaluate(() => getSelection()?.toString() ?? "");

/** A project in a copy of its own, made by another client. */
async function copyOf(ws: Workspace, name: string): Promise<string> {
  const main_path = await checkout(ws, "receipts");
  const { repository } = await ws.call("repository.add", { main_path });
  const [channel] = (await ws.call("channel.list", {})).items;
  const { id } = await ws.call("project.create", {
    agent_reading: false,
    channel_id: channel?.id ?? "",
    name,
    workspace: {
      kind: "worktree",
      repository_id: repository.id,
      setup: "skip",
    },
  });
  await expect(project(ws, name)).toBeVisible();
  return id;
}

/** It closes, and the keyboard is where it was. */
async function escapes(desk: Desk, from: Locator): Promise<void> {
  await desk.press("Escape");
  await expect(desk.menu).toHaveCount(0);
  await expect(from).toBeFocused();
}

test("sidebar_menu: every row has one, with the words the app has elsewhere", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const id = await copyOf(ws, "Gift cards");
  const row = project(ws, "Gift cards");

  // With the right button, the text under it isn't selected and nothing opens.
  const before = await hash(ws);
  const openMenu = () => row.locator(".name").click({ button: "right" });
  // The menu stays as it opened. Which tools there are is asked for before that,
  // once the pointer is on a row.
  await row.hover();
  await expect(async () => {
    await openMenu();
    const names = await entries(desk).allTextContents();
    if (names.length !== 7) await desk.press("Escape");
    expect(names.map((name) => name.trim())).toEqual([
      "Open",
      "New session",
      "New terminal",
      `Start ${TOOL}`,
      "Rename",
      "Close this project",
      "Move workspace to the Trash",
    ]);
  }).toPass();
  expect(await selected(ws)).toBe("");
  expect(await hash(ws)).toBe(before);
  expect(await violations(page)).toEqual([]);
  // What takes the folder away is the last one, and by itself.
  const parts = desk.menu.getByRole("group");
  await expect(parts.last().getByRole("menuitem")).toHaveCount(1);
  await desk.press("Escape");
  await expect(desk.menu).toHaveCount(0);

  // The page of the project has the same words on the buttons for it.
  await ws.open("projects", "project", id, "settings");
  for (const name of ["Close this project", "Move workspace to the Trash"])
    await expect(
      page.locator(".page").getByText(name, { exact: true }).first(),
    ).toBeVisible();

  // With the menu key, and with Shift and F10.
  const link = row.locator("a").first();
  for (const key of ["ContextMenu", "Shift+F10"]) {
    await link.focus();
    await desk.press(key);
    await expect(entries(desk).first()).toBeFocused();
    await escapes(desk, link);
  }
  // Its button is there for the keyboard as well, and says what it is for.
  const more = row.getByRole("button", { name: /^Menu for .*Gift cards/ });
  await link.focus();
  await expect(more).toBeVisible();
  await more.focus();
  await desk.press("Enter");
  await expect(more).toHaveAttribute("aria-expanded", "true");
  await escapes(desk, more);
  await expectReachable(page);

  // A project in a folder of the user's own only lets go of it.
  await project(ws, "checkout").click({ button: "right" });
  await expect(entries(desk).last()).toHaveText(/^Let go of this folder/);
  await desk.press("Escape");
  // A session has no folder.
  await session(ws, "Payment step").click({ button: "right" });
  await expect(entries(desk).last()).toHaveText(/^Close this session/);
});

test("sidebar_menu: it renames, closes with a way back, and asks before the Trash", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const id = await copyOf(ws, "Gift cards");
  const read = async () => (await ws.call("project.get", { id })).name;

  await project(ws, "Gift cards").click({ button: "right" });
  await entry(desk, "Rename").click();
  const field = page.locator(".tree-field");
  await expect(field).toBeFocused();
  // No more can be typed than the engine takes, so that no name is lost.
  await expect(field).toHaveAttribute("maxlength", "100");
  await field.fill("Not this one");
  await field.press("Escape");
  await expect(project(ws, "Gift cards").locator("a").first()).toBeFocused();
  await project(ws, "Gift cards").click({ button: "right" });
  await entry(desk, "Rename").click();
  await field.fill("Vouchers");
  await field.press("Enter");
  await expect(project(ws, "Vouchers")).toBeVisible();
  await expect.poll(read).toEqual({ text: "Vouchers" });

  await project(ws, "Vouchers").click({ button: "right" });
  await entry(desk, "Close this project").click();
  await expect(desk.toast).toContainText("\u{2068}Vouchers\u{2069} is closed.");
  await expect(project(ws, "Vouchers")).toHaveCount(0);
  await desk.toast.getByRole("button", { name: "Undo" }).click();
  await expect(project(ws, "Vouchers")).toBeVisible();

  await session(ws, "Payment step").click({ button: "right" });
  await entry(desk, "Close this session").click();
  await expect(session(ws, "Payment step")).toHaveCount(0);
  await desk.toast.getByRole("button", { name: "Undo" }).click();
  await expect(session(ws, "Payment step")).toBeVisible();

  // The Trash asks what it always asks, and nothing has gone before the answer.
  const { workspace } = await ws.call("project.get", { id });
  const folder = (workspace.path as { text: string }).text;
  await project(ws, "Vouchers").click({ button: "right" });
  await entry(desk, "Move workspace to the Trash").click();
  await expect(desk.dialog).toContainText("Vouchers");
  const go = desk.dialog.getByRole("button", { name: /Trash/ });
  await expect(go).toBeVisible();
  expect(existsSync(folder)).toBe(true);
  await desk.press("Escape");
  await expect(desk.dialog).toHaveCount(0);
  expect(existsSync(folder)).toBe(true);
  expect((await ws.call("project.get", { id })).workspace.state).toBe("ready");
});

test("sidebar_menu: it starts a terminal and a coding tool in the row it belongs to", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const other = await desk.another("Receipts");
  await session(ws, "Receipts").click({ button: "right" });
  await entry(desk, "New terminal").click();
  await expect
    .poll(() => hash(ws))
    .toContain(`#/projects/session/${other.session}/terminal/`);
  await desk.shows("Receipts, Session [Terminal 1]");
  await desk.isReady();

  const id = await copyOf(ws, "Gift cards");
  await project(ws, "Gift cards").click({ button: "right" });
  await entry(desk, `Start ${TOOL}`).click();
  await expect(desk.tab(TOOL)).toBeVisible();
  const [run] = (await ws.call("coding_run.list", {})).items;
  expect(run?.project_id).toBe(id);
  // It had no session yet, and has one with its own name now.
  expect(await hash(ws)).toContain(
    `#/projects/session/${run?.session_id}/run/`,
  );
  const begun = await ws.call("session.get", { id: run?.session_id as string });
  expect(begun).toMatchObject({
    project_id: id,
    title: { text: "Gift cards" },
    agents: [],
  });
});

test("one_name: a project and its only session are one row, until there is more to tell apart", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const id = await copyOf(ws, "Gift cards");
  await project(ws, "Gift cards").click({ button: "right" });
  await entry(desk, `Start ${TOOL}`).click();
  const row = project(ws, "Gift cards");
  const link = row.locator("a").first();
  await expect(link).toHaveAttribute("aria-current", "page");
  await expect(session(ws, "Gift cards")).toHaveCount(0);
  // The top bar says it once as well, and leads to the page of the project.
  const trail = page.locator(".trail");
  await expect(trail).toHaveText(`Gift cards/${TOOL}`);
  await page.locator(".tab-bar [role=tab]").first().click();
  await expect(trail).toHaveText("Gift cards");
  await expect(trail.getByRole("link")).toHaveAttribute(
    "aria-current",
    "location",
  );
  const runs = async () => (await ws.call("coding_run.list", {})).items;
  await expect
    .poll(async () => (await runs()).map((run) => run.terminal_id !== null))
    .toEqual([true]);
  const [run] = await runs();
  if (run === undefined) throw new Error("nothing has started");
  const its = run.session_id as string;
  const tool = await new Run(ws, run).ready();

  // The row has the marks of what runs in it, and leads there.
  await ws.open("projects", "session", desk.session);
  await tool.works();
  await expect(link).toHaveAccessibleName(
    /^Gift cards ?, a coding agent is at work$/,
  );
  await tool.asks();
  await expect(link).toHaveAccessibleName(
    /^Gift cards ?, waits for your answer$/,
  );
  await expect(row.locator(".tab-mark")).toHaveAttribute("data-state", "waits");
  await link.click();
  await expect.poll(() => hash(ws)).toContain(`#/projects/session/${its}`);
  expect(await violations(page)).toEqual([]);

  // Where it waits its name is said once, and it is the way there.
  await ws.open("home");
  const from = page.locator(".waiting-from").first();
  await expect(from).toContainText("Gift cards");
  const said = (await from.textContent()) ?? "";
  expect(said.split("Gift cards")).toHaveLength(2);
  await from.getByRole("link", { name: "Gift cards" }).click();
  await expect.poll(() => hash(ws)).toContain(`#/projects/session/${its}`);
  await ws.open("terminals");
  const running = page.getByRole("navigation", {
    name: "Everything that runs",
  });
  await expect(running.getByText("Gift cards")).toHaveCount(1);
  await expect(running.locator(".running-row")).toHaveCount(1);
  await ws.open("projects", "session", its, "settings");
  await expect(page.locator(".trail")).toHaveText("Gift cards/Settings");

  // One name is changed as one, and the keyboard stays on the row.
  await row.click({ button: "right" });
  await entry(desk, "Rename").click();
  await page.locator(".tree-field").fill("Vouchers");
  await page.locator(".tree-field").press("Enter");
  await expect
    .poll(async () => (await ws.call("session.get", { id: its })).title)
    .toEqual({ text: "Vouchers" });
  await expect(project(ws, "Vouchers")).toHaveCount(1);
  await expect(session(ws, "Vouchers")).toHaveCount(0);
  await expect(project(ws, "Vouchers").locator("a").first()).toBeFocused();

  // With another name, or with another session, there is a row for each.
  await ws.call("session.rename", { id: its, title: "The total" });
  await expect(session(ws, "The total")).toHaveCount(1);
  await ws.call("session.rename", { id: its, title: "Vouchers" });
  await expect(session(ws, "The total")).toHaveCount(0);
  await expect(session(ws, "Vouchers")).toHaveCount(0);
  await ws.call("session.create", {
    project_id: id,
    title: "Taxes",
    agents: [],
  });
  await expect(session(ws, "Taxes")).toHaveCount(1);
  await expect(session(ws, "Vouchers")).toHaveCount(1);
});

test("session_and_tab_keys: from one session to the next, also out of a terminal", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const newer = await desk.another("Receipts");
  // Without a session yet. The next stop is the project itself then.
  const id = await copyOf(ws, "Gift cards");
  const at = (where: string) => expect.poll(() => hash(ws)).toContain(where);
  await desk.terminalBy("Meta+t");
  // A program that shows every key it gets.
  await desk.type("cat -v");

  // In the order of the sidebar, where the newer one is first.
  await expect(ws.page.locator(".tree-own")).toContainText([
    "Receipts",
    "Payment step",
  ]);
  await desk.press("Control+Shift+Tab");
  await at(newer.session);
  await desk.press("Control+Tab");
  await at(desk.session);
  await expect(desk.inUse).toHaveCount(1);
  await desk.press("Control+Tab");
  await at(`${id}/new`);
  await desk.press("Control+Tab");
  await at(newer.session);
  // From a page that is no session, the first one.
  await ws.open("agents");
  await desk.press("Control+Tab");
  await at(newer.session);
  await desk.press("Control+Tab");
  await at(desk.session);
  // Two quick presses are two steps, whatever has been drawn in between.
  await desk.press("Control+Tab", "Control+Tab");
  await at(newer.session);
  await desk.press("Control+Shift+Tab", "Control+Shift+Tab");
  await at(desk.session);
  await desk.press("Control+Tab", "Control+Shift+Tab");
  await at(desk.session);
  // Nothing of it got to the program, and the keyboard is back with it.
  await expect(desk.inUse).toHaveCount(1);
  await desk.type("still here");
  await desk.reads(/still here\nstill here/);
  await desk.reads(/^(?![\s\S]*(\^I|\[Z))/);

  // The menu bar has both, for the mouse.
  await chooseInMenu(ws, "previous-session");
  await at(newer.session);
  await chooseInMenu(ws, "next-session");
  await at(desk.session);
});

test("session_and_tab_keys: to a tab by its number, and the last one with 9", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+t");
  await desk.terminalBy("Meta+t");
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2]`);
  await desk.press("Meta+2");
  await desk.shows(`${SESSION} [Terminal 1] Terminal 2`);
  await expect(desk.inUse).toHaveCount(1);
  await desk.press("Meta+1");
  await desk.shows(`[${SESSION}] Terminal 1 Terminal 2`);
  await desk.press("Meta+9");
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2]`);
  // There is no fourth one, so nothing happens.
  await desk.press("Meta+4");
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2]`);

  // Across the panes, from the left to the right.
  await desk.terminalBy("Meta+d");
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2] | [Terminal 3]`);
  await desk.press("Meta+2");
  await desk.shows(`${SESSION} [Terminal 1] Terminal 2 | [Terminal 3]`);
  await desk.press("Meta+4");
  await expect(
    desk.terminal("Terminal 3").locator(".xterm-helper-textarea"),
  ).toBeFocused();

  // Whoever holds Command sees which number a tab has, also in a terminal.
  const { page } = ws;
  const numbers = page.locator(".tab-number");
  await page.keyboard.down("Meta");
  await expect(numbers).toHaveText(["1", "2", "3", "4"]);
  await page.keyboard.up("Meta");
  await expect(numbers).toHaveCount(0);

  await chooseInMenu(ws, "tab-1");
  await desk.shows(`[${SESSION}] Terminal 1 Terminal 2 | [Terminal 3]`);
  await chooseInMenu(ws, "last-tab");
  await expect(
    desk.terminal("Terminal 3").locator(".xterm-helper-textarea"),
  ).toBeFocused();

  // While something is asked, no key leads away from it.
  await desk.press("Meta+p");
  await expect(desk.menu).toBeVisible();
  const before = await hash(ws);
  await desk.press("Meta+1", "Control+Tab");
  await desk.press("Escape");
  await expect(desk.menu).toHaveCount(0);
  expect(await hash(ws)).toBe(before);
});
