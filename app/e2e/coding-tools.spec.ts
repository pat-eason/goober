// Starting a coding tool from the work area, going on with one that has ended, and
// closing one: with a click or a key, in the folder of the project, and without a
// word from Goober. With stand-ins for both tools.

import { existsSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { CodingRun } from "@goober/protocol";
import { Desk } from "./desk.ts";
import { Installed } from "./stand-ins.ts";
import { Run, TOOL } from "./tools.ts";
import { expect, test, violations, type Workspace } from "./workspace.ts";

const SESSION = "Payment step, Session";
/** A turn is over, and nothing goes on after it. */
const AT_REST = {
  stop_hook_active: false,
  background_tasks: [],
  session_crons: [],
};
const GO_ON = "Go on with this conversation";

const plus = (desk: Desk) =>
  desk.page.getByRole("button", { name: "New tab", exact: true });
const entry = (desk: Desk, name: string | RegExp) =>
  desk.menu.getByRole("menuitem", { name });
/** The entries of one part of the menu. */
const part = (desk: Desk, name: string) =>
  desk.menu.getByRole("group", { name }).getByRole("menuitem");

const runs = async (ws: Workspace): Promise<CodingRun[]> =>
  (await ws.call("coding_run.list", {})).items;

const waiting = async (ws: Workspace): Promise<number> =>
  (await ws.call("inbox.items", {})).items.length;

/** The one that was started last, once it takes orders. */
async function newest(ws: Workspace, count: number): Promise<Run> {
  // It is listed before its terminal is there.
  const inTerminals = async () =>
    (await runs(ws)).filter(({ terminal_id }) => terminal_id !== null).length;
  await expect.poll(inTerminals).toBe(count);
  const [run] = (await runs(ws)).sort((a, b) => b.created_at - a.created_at);
  return new Run(ws, run as CodingRun).ready();
}

/** What a tool was started with. */
const callOf = async (ws: Workspace, { terminal }: Run) =>
  JSON.parse(
    await readFile(join(ws.goober.dir, "home/tools", terminal, "call"), "utf8"),
  ) as { argv: string[]; cwd: string };

test("tool_from_menu: a click starts it in this session, in front, and says nothing to it", async ({
  ws,
}) => {
  await new Installed(ws).install("claude");
  const desk = await Desk.open(ws);
  await plus(desk).click();
  await expect(desk.menu.getByRole("menuitem")).toContainText([
    "Terminal",
    "Claude Code",
    "Codex",
    "Plan",
  ]);
  expect(await violations(desk.page)).toEqual([]);
  await entry(desk, TOOL).click();
  const run = await newest(ws, 1);
  await desk.shows(`${SESSION} [${TOOL}, Coding agent]`);
  await expect(desk.inUse).toHaveCount(1);

  const [stored] = await runs(ws);
  expect(stored?.session_id).toBe(desk.session);
  const { argv, cwd } = await callOf(ws, run);
  // An option for its hooks and the id of the conversation. No text.
  expect(argv).toHaveLength(4);
  expect(argv.filter((it) => it.startsWith("-"))).toEqual([
    "--settings",
    "--session-id",
  ]);
  const project = await ws.call("project.get", { id: desk.project });
  expect(project.workspace?.path).toMatchObject({ text: cwd });

  // It is at work, and the row of its session says so to whoever is elsewhere.
  await run.works();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent, at work]`);
  const row = desk.page.locator(".tree-session", { hasText: "Payment step" });
  await expect(row).toHaveAccessibleName(/a coding agent is at work$/);
  await expect(row.locator('.tab-mark[data-state="works"]')).toBeVisible();
});

test("tool_from_key: the key starts the usual one, and pressed twice only once", async ({
  ws,
}) => {
  const installed = new Installed(ws);
  await installed.install("claude");
  // It takes its time to say which version it is, as some do.
  const at = join(installed.home, "slow/codex");
  await installed.install("codex", { at });
  const slow = `#!/bin/sh\nsleep 1\nexec "${at}" "$@"\n`;
  await writeFile(installed.place("codex"), slow, { mode: 0o755 });
  await ws.call("settings.set", { key: "tools.build_with", value: "codex" });
  const desk = await Desk.open(ws);
  await desk.tabs.first().focus();
  await desk.press("Meta+Alt+t");
  await expect(desk.toast).toContainText("Starting Codex.");
  await desk.press("Meta+Alt+t");
  // This one says nothing of itself before its first turn. So after ten seconds its
  // tab says that too.
  await expect(desk.tabs).toHaveCount(2);
  await expect(desk.tabs.last()).toHaveAccessibleName(/^Codex, Coding agent/);
  // What it said while it was on its way is gone with that.
  await expect(desk.toast).toHaveCount(0);
  await desk.page.waitForTimeout(1_500);
  expect((await runs(ws)).map(({ tool }) => tool)).toEqual(["codex"]);

  // The other one has its place in the menu, whatever the usual one is.
  await plus(desk).click();
  await expect(entry(desk, "Codex")).toContainText("\u{2325}\u{2318}T");
  await entry(desk, TOOL).click();
  await expect(desk.tabs).toHaveCount(3);
  await expect(desk.tabs.last()).toHaveAccessibleName(`${TOOL}, Coding agent`);
  expect((await runs(ws)).map(({ tool }) => tool).sort()).toEqual([
    "claude",
    "codex",
  ]);
});

test("tool_missing: it says so, with the way to what helps, and opens nothing", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await plus(desk).click();
  await entry(desk, "Codex").click();
  await expect(desk.toast).toContainText(
    "Goober doesn't find Codex on this Mac.",
  );
  await desk.shows(`[${SESSION}]`);
  expect(await runs(ws)).toEqual([]);
  // From then on the menu says it before the click.
  await plus(desk).click();
  await expect(entry(desk, /^Codex, not found on this Mac$/)).toContainText(
    "Not found",
  );
  await desk.press("Escape");
  await desk.toast.getByRole("link", { name: "Coding tools" }).click();
  await expect(
    desk.page.getByRole("heading", { name: "Coding tools" }).first(),
  ).toBeVisible();
});

test("tool_goes_on: after the engine ended, in the same tab and the same conversation", async ({
  ws,
}) => {
  await new Installed(ws).install("claude");
  const desk = await Desk.open(ws);
  await plus(desk).click();
  await entry(desk, TOOL).click();
  const run = await newest(ws, 1);
  await desk.shows(`${SESSION} [${TOOL}, Coding agent]`);
  const [, , , conversation] = (await callOf(ws, run)).argv;
  await run.works();
  await run.fire("Stop", AT_REST);

  await ws.restart();
  await desk.show();
  await desk.shows(`${SESSION} [${TOOL}, ended, Coding agent]`);
  const button = desk.page.getByRole("button", { name: GO_ON });
  await expect(button).toBeVisible();
  expect(await violations(desk.page)).toEqual([]);
  await button.click();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent]`);
  await expect(button).toHaveCount(0);

  // The tab is there before the engine has a terminal for it.
  await expect
    .poll(async () => (await runs(ws))[0]?.terminal_id ?? null)
    .not.toBeNull();
  const [now] = await runs(ws);
  expect(await runs(ws)).toHaveLength(1);
  expect(now?.id).toBe(run.id);
  expect(now?.terminal_id).not.toBe(run.terminal);
  const again = await new Run(ws, now as CodingRun).ready();
  const { argv } = await callOf(ws, again);
  expect(argv.slice(2)).toEqual(["--resume", conversation]);
  // The keyboard is in it, and it is the only terminal that is left of the run.
  await expect(desk.inUse).toHaveCount(1);
  const { items } = await ws.call("terminal.list", {});
  const running = items.filter(({ state }) => state === "running");
  expect(running.map(({ id }) => id)).toEqual([again.terminal]);
});

test("tool_goes_on: one that nobody has asked anything begins, in the same tab", async ({
  ws,
}) => {
  await new Installed(ws).install("claude");
  const desk = await Desk.open(ws);
  await plus(desk).click();
  await entry(desk, TOOL).click();
  const run = await newest(ws, 1);
  const [, , , conversation] = (await callOf(ws, run)).argv;

  await ws.restart();
  await desk.show();
  await desk.page.getByRole("button", { name: GO_ON }).click();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent]`);
  await expect
    .poll(async () => (await runs(ws))[0]?.terminal_id ?? null)
    .not.toBeNull();
  const [now] = await runs(ws);
  expect(now?.id).toBe(run.id);
  // Its tool has kept no conversation without a word in it, and would find none.
  const again = await new Run(ws, now as CodingRun).ready();
  const { argv } = await callOf(ws, again);
  expect(argv.slice(2)).toEqual(["--session-id", expect.any(String)]);
  expect(argv[3]).not.toBe(conversation);
  await again.works();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent, at work]`);
});

test("tool_closes: at rest without a question, at work after one, and both can go on", async ({
  ws,
}) => {
  await new Installed(ws).install("claude");
  const desk = await Desk.open(ws);
  const begin = async (count: number) => {
    await plus(desk).click();
    await entry(desk, TOOL).first().click();
    return newest(ws, count);
  };
  const first = await begin(1);
  await first.works();
  await first.fire("Stop", AT_REST);
  await desk.shows(`${SESSION} [${TOOL}, Coding agent]`);
  await desk.press("Meta+w");
  await desk.shows(`[${SESSION}]`);
  await expect(desk.dialog).toHaveCount(0);
  await expect.poll(() => first.state()).toMatch(/^(parked|ended)$/);
  // Whoever closes something has seen it.
  expect(await waiting(ws)).toBe(0);

  const second = await begin(2);
  await second.works();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent, at work]`);
  await desk.press("Meta+w");
  await expect(desk.dialog).toContainText(`End "\u{2068}${TOOL}\u{2069}"?`);
  await expect(desk.dialog).toContainText("Something still goes on in it");
  expect(await violations(desk.page)).toEqual([]);
  await desk.dialog.getByRole("button", { name: "Cancel" }).click();
  // For as long as it asks, no key goes past it.
  await expect(desk.dialog).toHaveCount(0);
  expect(await second.state()).toBe("working");
  await desk.press("Meta+w");
  await desk.dialog.getByRole("button", { name: "End it" }).click();
  await desk.shows(`[${SESSION}]`);
  await expect.poll(() => second.state()).toBe("ended");
  expect(await waiting(ws)).toBe(0);

  await plus(desk).click();
  await expect(part(desk, "Go on with")).toHaveCount(2);
  await part(desk, "Go on with").first().click();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent]`);
  await expect.poll(() => second.state()).toBe("idle");
  await plus(desk).click();
  await expect(part(desk, "Go on with")).toHaveCount(1);
  await desk.press("Escape");

  // Another session has nothing of it.
  const other = await desk.another("Receipts");
  await other.show();
  await plus(other).click();
  await expect(part(other, "Go on with")).toHaveCount(0);
});

test("tool_in_project_only: not among the terminals of the home folder", async ({
  ws,
}) => {
  await new Installed(ws).install("claude");
  const desk = await Desk.open(ws);
  await desk.page.getByRole("link", { name: "Terminals", exact: true }).click();
  await plus(desk).click();
  await expect(desk.menu.getByRole("menuitem")).toHaveCount(1);
  await desk.press("Escape");
  await desk.press("Meta+Alt+t");
  await expect(desk.toast).toContainText("A coding tool works in a project.");
  expect(existsSync(join(ws.goober.dir, "home/tools"))).toBe(false);
});

test("tool_before_session: beside a new session, without an agent for the chat", async ({
  ws,
}) => {
  await new Installed(ws).install("claude");
  const { project } = await ws.project();
  await ws.open("projects", "project", project, "new");
  const { page } = ws;
  await page.getByRole("button", { name: "New tab", exact: true }).click();
  await page.getByRole("menuitem", { name: TOOL }).click();
  const run = await newest(ws, 1);
  const tab = page.getByRole("tab", { name: `${TOOL}, Coding agent` });
  await expect(tab).toHaveAttribute("aria-selected", "true");
  expect((await runs(ws))[0]?.session_id).toBeNull();

  // No session has it, so the project says what goes on.
  await page.getByRole("link", { name: "Home", exact: true }).click();
  await run.works();
  const row = page.locator(".tree-project");
  const mark = row.locator('.tab-mark[data-state="works"]');
  await expect(row).toHaveAccessibleName(/, a coding agent is at work$/);
  await expect(mark).toBeVisible();
  await run.asks("pnpm test");
  await expect(
    page.getByRole("button", { name: /Claude Code waits for your answer/ }),
  ).toBeVisible();
  await expect(mark).toBeHidden();
  // And a click on it leads there.
  await row.click();
  await expect(tab.or(page.getByRole("tab", { name: TOOL }))).toBeVisible();
});
