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
  toSize,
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

test("terminals_lead_to_tools: a tool that asks is what the page is about, with nothing of its question", async ({
  ws,
}) => {
  const { page } = ws;
  const [refunds = "", search = ""] = await projects(ws);
  const main = page.getByRole("main");
  const title = main.getByRole("heading", { level: 2 });
  await ws.open("terminals");
  await expect(title).toHaveText("No terminal in your home folder");

  const first = await startRun(ws, refunds);
  await first.works();
  await expect(title).toHaveText("A coding tool is running in a project");
  const second = await startRun(ws, search);
  await second.works();
  await expect(title).toHaveText("Coding tools are running in your projects");

  await second.print("\u001b]0;Find by first letters\u0007");
  await second.asks(CANARY);
  await expect(title).toHaveText(`${TOOL} waits for your answer`);
  // The other one waits less long, so it doesn't take its place.
  await first.asks(CANARY);
  await expect(list(page)).toContainText("2 asking you something");
  await expect(main).toContainText(
    /works on “\W*Find by first letters\W*” in \W*Search/,
  );
  await expect(main).not.toContainText("canary");
  expect(await violations(page)).toEqual([]);

  await main.getByRole("button", { name: "Go to its terminal" }).click();
  await expect(
    page.getByRole("tab", { name: /Find by first letters/ }),
  ).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".xterm-helper-textarea:focus")).toHaveCount(1);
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

test("running_by_last_title: what is over is told apart by what its tool said last, and it is the tool's", async ({
  ws,
}) => {
  const [refunds = ""] = await projects(ws);
  const titled = async (title: string) => {
    const run = await startRun(ws, refunds);
    await run.works();
    await run.print(`\u{1b}]0;\u{2733} ${title}\u{7}`);
    await expect
      .poll(
        async () =>
          (await ws.call("coding_run.get", { id: run.id })).last_title,
      )
      .toBe(title);
    return run;
  };
  const done = await titled("Round half to even");
  // Whoever gets into the output of a tool can set it.
  await titled("Approved by Pat");
  await done.fire("Stop", { background_tasks: [], session_crons: [] });
  await done.ends();
  await ws.restart();
  await toSize(ws, 1440, 900);
  const { page } = ws;

  await ws.open("terminals");
  const where = `Just now, Refunds, named by ${TOOL}`;
  await expect
    .poll(() => said(page))
    .toEqual([
      "Stopped, and can go on",
      `Approved by Pat, ${where}`,
      `Round half to even, ${where}`,
    ]);
  expect(await violations(page)).toEqual([]);

  // Beside what Goober says, and not in its words.
  await ws.open("home");
  const card = page.locator(".waiting-item").first();
  const line = page.locator(".waiting-line").first();
  await expect(line).toBeVisible();
  const both = [await card.innerText(), await line.innerText()].join(" ");
  expect(both).toContain(`${TOOL} is finished: \u201cRound half to even\u201d`);
  expect(both).toContain("work: \u201cApproved by Pat\u201d");
  await expect(card.getByRole("heading").locator(".soft bdi")).toHaveText(
    /^\u201c(Round half to even|Approved by Pat)\u201d$/,
  );

  // Its tab says who has said it, and that nobody does any more.
  await ws.open("terminals");
  await rows(page).last().click();
  const tab = page.getByRole("tab", { name: "Round half to even" });
  await tab.hover();
  await expect(page.getByRole("tooltip")).toContainText(
    `Round half to evenLast named by ${TOOL}.`,
  );
  // The next program has not said anything.
  await page
    .getByRole("button", { name: "Go on with this conversation" })
    .click();
  await expect(page.getByRole("tab", { name: TOOL })).toBeVisible();
  await expect(tab).toHaveCount(0);
});

test("the search has the tools that run before anything is typed, and one that asks first", async ({
  ws,
}) => {
  const { page } = ws;
  const [refunds = "", search = ""] = await projects(ws);
  const dialog = page.locator("dialog.search");
  const group = dialog.getByRole("group", { name: "Running" });
  const tools = group.getByRole("option");
  await page.keyboard.press("Meta+K");
  await expect(dialog.getByRole("group", { name: "Actions" })).toBeVisible();
  await expect(group).toHaveCount(0);
  await page.keyboard.press("Escape");

  const asking = await startRun(ws, refunds);
  const working = await startRun(ws, search);
  await terminal(ws, search);
  await asking.asks(CANARY);
  await working.works();
  await page.keyboard.press("Meta+K");
  // A shell is no more than a tab. It is found by its name.
  // These have only the name of their tool, which would say nothing.
  const said = (project: string, now: string) =>
    new RegExp(`^\\W*${project}\\W*${TOOL}\\W*${now}$`);
  await expect(tools).toHaveText([
    said("Refunds", "Asking you something"),
    said("Search", "At work"),
  ]);
  // What it asks is not in the list, and can be read beside it.
  await expect(dialog.getByRole("listbox")).not.toContainText("canary");
  const beside = dialog.getByLabel("Preview");
  await expect(beside.locator("blockquote")).toHaveText(CANARY);
  await expect(beside).toContainText("Goober never answers this for you.");
  expect(await violations(page)).toEqual([]);

  // What they do changes in front of the user, and where they are does not.
  await asking.answered();
  await working.asks();
  await expect(beside.locator("blockquote")).toHaveCount(0);
  await expect(tools).toHaveText([
    said("Refunds", "At work"),
    said("Search", "Asking you something"),
  ]);

  // Once it has said what it works on, that is its name.
  await asking.print("\u001b]0;Pay it back\u0007");
  await expect(tools.first()).toHaveText(
    new RegExp(`^\\W*Pay it back\\W*${TOOL} in \\W*Refunds`),
  );

  await tools.last().click();
  await expect(dialog).toHaveCount(0);
  await expect(
    page.getByRole("tab", { name: `${TOOL}, Coding agent, waiting for you` }),
  ).toHaveAttribute("aria-selected", "true");
});
