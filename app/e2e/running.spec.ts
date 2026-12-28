// The list of everything that runs, in all projects: terminals and coding tools,
// where they are and what they do. With stand-ins for the coding tools.

import type { Page } from "@playwright/test";
import { quietShell } from "./terminals.ts";
import { installTool, type Run, startRun, TOOL } from "./tools.ts";
import { chooseInMenu } from "./waiting.ts";
import {
  checkout,
  expect,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const CANARY = "canary-in-a-terminal";

const list = (page: Page) =>
  page.getByRole("navigation", { name: "Everything that runs" });
const rows = (page: Page) => list(page).getByRole("button");

/** What the list says, a line for each row, with what it is below. */
const said = (page: Page) =>
  list(page)
    .locator(".tree-project, .running-session, .running-group, .running-row")
    .evaluateAll((all) =>
      all.map((each) =>
        (each.textContent ?? "").replace(/[\u2066-\u2069]/g, ""),
      ),
    );

/** Three projects with their own folders. */
async function projects(ws: Workspace): Promise<string[]> {
  await quietShell(ws.goober);
  await installTool(ws);
  const channel = await ws.call("channel.create", { name: "Work" });
  const main_path = await checkout(ws, "shop");
  const { repository } = await ws.call("repository.add", { main_path });
  const made: string[] = [];
  for (const name of ["Refunds", "Search", "Gift cards"]) {
    const { id } = await ws.call("project.create", {
      agent_reading: false,
      channel_id: channel.id,
      name,
      workspace: {
        kind: "worktree",
        repository_id: repository.id,
        setup: "skip",
      },
    });
    made.push(id);
  }
  return made;
}

const terminal = (ws: Workspace, project?: string) =>
  ws.call("terminal.spawn", {
    cols: 80,
    rows: 24,
    ...(project === undefined ? {} : { project_id: project }),
  });

test("everything_that_runs: of all projects, with what each does, and a click leads to its tab", async ({
  ws,
}) => {
  const { page } = ws;
  const [refunds = "", search = "", cards = ""] = await projects(ws);
  await ws.open("terminals");
  await expect(list(page)).toContainText("Nothing runs right now.");

  const runs: Run[] = [];
  for (const project of [refunds, search]) {
    const run = await startRun(ws, project);
    await run.works();
    runs.push(run);
  }
  for (const project of [refunds, cards, cards, undefined])
    await terminal(ws, project);
  await expect
    .poll(() => said(page))
    .toEqual([
      "Refunds",
      `${TOOL}, At work`,
      "Terminal 1",
      "Search",
      `${TOOL}, At work`,
      "Gift cards",
      "Terminal 1",
      "Terminal 2",
      "Home folder",
      "Terminal 1",
    ]);
  await expect(list(page)).toContainText("2 at work.");

  // It says so by itself when one of them asks, and when one has ended.
  await runs[1]?.asks(CANARY);
  await expect(rows(page).nth(2)).toHaveText(`${TOOL}, Asking you something`);
  await expect(rows(page).nth(2).locator("[data-waiting]")).toBeVisible();
  await expect(list(page)).toContainText("1 asking you something, 1 at work.");
  await expect(list(page)).not.toContainText("canary");
  expect(await violations(page)).toEqual([]);

  await rows(page).nth(2).click();
  await expect(
    page.getByRole("tab", { name: `${TOOL}, Coding agent, waiting for you` }),
  ).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".xterm-helper-textarea:focus")).toHaveCount(1);

  // Back with the menu, which has a key for it.
  await chooseInMenu(ws, "running");
  await expect(list(page)).toBeVisible();
  await rows(page).last().click();
  await expect(page.getByRole("tab", { name: "Terminal 1" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect(list(page)).toBeVisible();
});

test("running_in_sessions: what is in a session is below its name", async ({
  ws,
}) => {
  await quietShell(ws.goober);
  const { session, project } = await ws.answered("Payment step");
  await ws.open("projects", "session", session);
  await ws.page.locator(".tab-bar").waitFor();
  await ws.page.keyboard.press("Meta+t");
  await expect(ws.page.getByRole("tab", { name: "Terminal 1" })).toBeVisible();
  await terminal(ws, project);
  await ws.open("terminals");
  const [name, ...rest] = await expect
    .poll(() => said(ws.page))
    .toHaveLength(4)
    .then(() => said(ws.page));
  expect(name).not.toBe("");
  expect(rest).toEqual(["Terminal 2", "Payment step", "Terminal 1"]);
});

test("running_after_restart: nothing runs, and what can go on is there with one click", async ({
  ws,
}) => {
  const [refunds = ""] = await projects(ws);
  const run = await startRun(ws, refunds);
  await run.works();
  await ws.restart();
  await ws.open("terminals");
  const { page } = ws;
  await expect(list(page)).toContainText("Nothing runs right now.");
  await expect
    .poll(() => said(page))
    .toEqual(["Stopped, and can go on", `Refunds, ${TOOL}, just now`]);
  await rows(page).click();
  await page
    .getByRole("button", { name: "Go on with this conversation" })
    .click();
  await chooseInMenu(ws, "running");
  await expect
    .poll(() => said(page))
    .toEqual(["Refunds", `${TOOL}, Ready for you`]);
});
