// A new piece of work, from its name to a coding tool that runs in it. With real
// repositories, an engine of its own and stand-ins for the tools.

import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { CodingRun, Project } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { SlowGit } from "./slow-git.ts";
import { Installed } from "./stand-ins.ts";
import { Run, TOOL } from "./tools.ts";
import {
  checkout,
  expect,
  git,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const button = (page: Page, name: string | RegExp) =>
  page.getByRole("button", { name, exact: typeof name === "string" });
const line = (page: Page) => page.locator(".copy-line");
const panel = (page: Page) => page.locator(".workspace-panel");
const tabs = (page: Page) => page.locator(".tab-bar [role=tab]");
const message = (page: Page) => page.getByLabel("Message for a new session");
const projectName = (page: Page) => page.getByLabel("Project name");
const branchField = (page: Page) => page.getByLabel("Branch", { exact: true });
const hash = (page: Page) => page.evaluate(() => location.hash);

interface Made {
  channel: string;
  repository: string;
  main: string;
}

/** Somebody with an agent that can answer, a coding tool and a repository. */
async function ready(ws: Workspace): Promise<Made> {
  await new Installed(ws).install("claude");
  const { margo } = await ws.onboard();
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const { id: channel } = await ws.call("channel.create", {
    name: "Growth",
    agents: [margo],
  });
  const main = await checkout(ws, "shop");
  const { repository } = await ws.call("repository.add", { main_path: main });
  return { channel, repository: repository.id, main };
}

const projects = async (ws: Workspace): Promise<Project[]> =>
  (await ws.call("project.list", {})).items;

async function projectCalled(ws: Workspace, name: string): Promise<Project> {
  let found: Project | undefined;
  await expect
    .poll(async () => {
      const isIt = ({ name: its }: Project) =>
        its !== "purged" && its.text === name;
      found = (await projects(ws)).find(isIt);
      return found !== undefined;
    })
    .toBe(true);
  return found as Project;
}

const runs = async (ws: Workspace): Promise<CodingRun[]> =>
  (await ws.call("coding_run.list", {})).items;

/** The only one there is, once it takes orders. */
async function onlyRun(ws: Workspace): Promise<Run> {
  await expect.poll(async () => (await runs(ws)).length).toBe(1);
  return new Run(ws, (await runs(ws))[0] as CodingRun).ready();
}

const callOf = async (ws: Workspace, { terminal }: Run) =>
  JSON.parse(
    await readFile(join(ws.goober.dir, "home/tools", terminal, "call"), "utf8"),
  ) as { argv: string[]; cwd: string };

const pathOf = ({ workspace: { path } }: Project): string => {
  if (path === "purged") throw new Error("it has no path");
  return path.text;
};

const stateOf = async (ws: Workspace, id: string) =>
  (await ws.call("project.get", { id })).workspace.state;

async function openForm(ws: Workspace, { channel }: Made): Promise<void> {
  await ws.open("projects", "new-project", channel);
  await expect(ws.page.getByLabel("Start from")).toHaveValue(/^refs\/heads\//);
}

test("create_lands_in_work_area: a name and Enter, and the coding tool runs in its own copy", async ({
  ws,
}) => {
  const made = await ready(ws);
  const slow = await SlowGit.hold(ws, made.main);
  const { page } = ws;
  await openForm(ws, made);
  await page.getByRole("radio", { name: TOOL }).check();
  await projectName(page).fill("ABC-123 Gift cards");
  await expect(branchField(page)).toHaveValue("goober/abc-123-gift-cards");
  await projectName(page).press("Enter");

  // At work at once, while git is still at it. The line says what goes on.
  const project = await projectCalled(ws, "ABC-123 Gift cards");
  await expect(page.locator("main h1")).toHaveText("New session");
  expect(await hash(page)).toBe(`#/projects/project/${project.id}/new`);
  await expect(line(page)).toContainText("Making the copy.");
  await expect(line(page)).toContainText(`${TOOL} starts when it's done.`);
  await slow.begun();
  expect(await runs(ws)).toEqual([]);
  expect(await violations(page)).toEqual([]);
  // What is written meanwhile stays, and nothing takes the keyboard from it.
  await message(page).fill("Half a thought");
  // The page about the copy is one click away, and so is the way back.
  await line(page).getByRole("link", { name: "Details" }).click();
  await expect(panel(page)).toContainText("Setting up the workspace");
  await page.goBack();
  await expect(message(page)).toHaveValue("Half a thought");

  await slow.works();
  const run = await onlyRun(ws);
  await expect(line(page)).toHaveCount(0);
  await expect(tabs(page)).toHaveCount(2);
  await expect(message(page)).toHaveValue("Half a thought");
  const { argv, cwd } = await callOf(ws, run);
  expect(cwd).toBe(pathOf(project));
  // An option for its hooks and the id of its conversation. No text.
  expect(argv).toHaveLength(4);
  expect(argv.join(" ")).not.toContain("Gift");
  expect(await git(cwd, "branch", "--show-current")).toBe(
    "goober/abc-123-gift-cards",
  );
  expect(await ws.requests()).toEqual([]);

  // The next one from here begins the same way.
  await openForm(ws, made);
  await expect(page.getByRole("radio", { name: TOOL })).toBeChecked();
});

test("unmade: git fails while somebody is at work, and one button makes it after all", async ({
  ws,
}) => {
  const made = await ready(ws);
  const slow = await SlowGit.hold(ws, made.main);
  const { page } = ws;
  await openForm(ws, made);
  await page.getByRole("radio", { name: TOOL }).check();
  await projectName(page).fill("Gift cards");
  await projectName(page).press("Enter");
  await expect(line(page)).toContainText("Making the copy.");
  const { id } = await projectCalled(ws, "Gift cards");
  await slow.begun();
  await ws.script([{ text: ["With the total."] }]);
  await message(page).fill("Where do we start?");
  await button(page, "Start").click();
  const session = await ws.begun();
  await ws.quiet(session);
  const next = page.locator(".session .composer textarea");
  await next.fill("Half a thought");

  await slow.fails();
  await expect(line(page)).toContainText("The copy couldn't be made.");
  await expect(line(page)).toContainText("A filter that the repository uses");
  await expect(line(page)).toContainText(`${TOOL} hasn't started.`);
  expect(await stateOf(ws, id)).toBe("missing");
  expect(await slow.branches()).toEqual(["main"]);
  // Nothing of what was said or written is lost, and nothing runs anywhere.
  await expect(next).toHaveValue("Half a thought");
  await expect(page.locator(".session")).toContainText("With the total.");
  expect(await runs(ws)).toEqual([]);
  expect((await ws.call("terminal.list", {})).items).toEqual([]);
  expect(await violations(page)).toEqual([]);

  await line(page).getByRole("link", { name: "See what you can do" }).click();
  await expect(panel(page)).toContainText(
    "Goober couldn't make this workspace",
  );
  await expect(panel(page)).not.toContainText("moved or deleted");
  await expect(panel(page).getByRole("alert")).toContainText(
    "A filter that the repository uses for its files failed",
  );
  const said = panel(page).getByRole("region", { name: "What git said" });
  await expect(said).toContainText("~/bin/odd is missing");
  await expect(said).not.toContainText(ws.goober.dir);
  await expect(panel(page)).toContainText("on the branch goober/gift-cards");
  // The name was not the reason, so nobody is asked for another one.
  await expect(panel(page).getByRole("textbox")).toHaveCount(0);
  await expect(panel(page)).toContainText(`${TOOL} starts when it's done.`);
  expect(await violations(page)).toEqual([]);

  // It fails again, and says so again in the same place.
  await button(page, "Try again").click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "missing");
  await expect(button(page, "Try again")).toBeEnabled();
  await expect(page.locator(".toast")).toHaveCount(0);

  await slow.works();
  await button(page, "Try again").click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "ready");
  const run = await onlyRun(ws);
  const project = await ws.call("project.get", { id });
  expect((await callOf(ws, run)).cwd).toBe(pathOf(project));
  expect((await runs(ws))[0]?.session_id).toBe(session);
  expect(await slow.branches()).toEqual(["goober/gift-cards", "main"]);
  await ws.open("projects", "session", session);
  await expect(line(page)).toHaveCount(0);
  await expect(tabs(page)).toHaveCount(2);
});

test("unmade: somebody took the branch meanwhile, so it gets another name", async ({
  ws,
}) => {
  const made = await ready(ws);
  const slow = await SlowGit.hold(ws, made.main);
  const { page } = ws;
  await openForm(ws, made);
  await page.getByRole("radio", { name: "Your agents" }).check();
  await projectName(page).fill("Gift cards");
  await projectName(page).press("Enter");
  const { id } = await projectCalled(ws, "Gift cards");
  await slow.begun();
  await ws.script([{ text: ["Yes."] }]);
  await message(page).fill("Where do we start?");
  await button(page, "Start").click();
  await ws.quiet(await ws.begun());
  await slow.fails();
  await expect(line(page)).toContainText("The copy couldn't be made.");
  await git(made.main, "branch", "goober/gift-cards");
  await slow.works();

  await ws.open("projects", "project", id, "page");
  await button(page, "Try again").click();
  await expect(panel(page).getByRole("alert").first()).toContainText(
    "The repository has a branch with this name already.",
  );
  await expect(branchField(page)).toBeFocused();
  await expect(branchField(page)).toHaveValue("goober/gift-cards");
  await branchField(page).fill("goober/gift cards");
  await expect(panel(page)).toContainText("A branch can't have spaces.");
  await button(page, "Try again").click();
  expect(await stateOf(ws, id)).toBe("missing");
  await branchField(page).fill("goober/gift-cards-2");
  await button(page, "Try again").click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "ready");
  const project = await ws.call("project.get", { id });
  expect(project.workspace.branch).toEqual({ text: "goober/gift-cards-2" });
});

test("unmade: nothing was begun in it, so the form comes back with all that was typed", async ({
  ws,
}) => {
  const made = await ready(ws);
  await git(made.main, "branch", "release");
  const slow = await SlowGit.hold(ws, made.main);
  const { page } = ws;
  await openForm(ws, made);
  await page.getByRole("radio", { name: "Terminal" }).check();
  await page.getByLabel("Start from").selectOption("refs/heads/release");
  await projectName(page).fill("Gift cards");
  await branchField(page).fill("feature/gift");
  await branchField(page).press("Enter");
  const { workspace } = await projectCalled(ws, "Gift cards");
  await slow.begun();
  await message(page).fill("Half a thought");
  await slow.fails();

  await expect(page.locator(".page h1")).toHaveText("New project");
  await expect(page.getByRole("alert").first()).toContainText(
    "A filter that the repository uses",
  );
  await expect(projectName(page)).toHaveValue("Gift cards");
  await expect(branchField(page)).toHaveValue("feature/gift");
  await expect(page.getByLabel("Start from")).toHaveValue("refs/heads/release");
  await expect(page.getByRole("radio", { name: "Terminal" })).toBeChecked();
  await expect(page.locator(".making")).toContainText(
    "The message you had begun is kept.",
  );
  expect(await projects(ws)).toEqual([]);
  expect(await slow.branches()).toEqual(["main", "release"]);
  expect(existsSync((workspace.path as { text: string }).text)).toBe(false);
  expect((await ws.call("terminal.list", {})).items).toEqual([]);

  await slow.works();
  await button(page, "Create project").click();
  const again = await projectCalled(ws, "Gift cards");
  await expect.poll(() => stateOf(ws, again.id)).toBe("ready");
  await expect(tabs(page)).toHaveCount(2);
  await tabs(page).first().click();
  await expect(message(page)).toHaveValue("Half a thought");
});
