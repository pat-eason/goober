// Repositories, projects made from them, and the way of a workspace to the Trash
// and back. All of it on the screen, with the real engine and throwaway
// repositories. The engine of a development build has a folder for the Trash in
// its data directory, so nothing here reaches the one of whoever runs this.

import { existsSync } from "node:fs";
import {
  appendFile,
  chmod,
  mkdir,
  readdir,
  readFile,
  rename,
  rm,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import type { Project } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { SlowGit } from "./slow-git.ts";
import {
  checkout,
  expect,
  expectReachable,
  git,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const NOT_A_SANDBOX =
  "Separate files and branch, not a sandbox. Programs running here can still reach your other files, and share this repository's git settings, hooks and stashes.";
const ABOUT_SETUP =
  "Runs once in the new workspace through your shell. Only what you type here. Do not put secrets in it. A command such as an install runs the repository's own scripts.";

const heading = (page: Page) => page.locator(".page h1");
const button = (page: Page, name: string | RegExp) =>
  page.getByRole("button", { name, exact: typeof name === "string" });
const panel = (page: Page) => page.locator(".workspace-panel");
const log = (page: Page) => page.getByRole("region", { name: "Setup log" });
/** It is in the page only while it asks something. */
/** One that was closed is on the page for a moment longer. */
const dialog = (page: Page) => page.locator("dialog[open]");
const group = (page: Page, kind: string) =>
  dialog(page).locator(`[data-group="${kind}"]`);
const tick = (page: Page) =>
  dialog(page).getByRole("checkbox", { name: /looked at what's in this/ });
const command = (page: Page) => page.getByLabel(/^Run this/);
const files = (page: Page) => page.getByLabel(/^Copy these ignored files/);
/** Both are folded away in the form for a project. */
const openSetup = (page: Page) => page.getByText("Setup (optional)").click();

const projectIn = (page: Page): Promise<string> =>
  page.evaluate(() => decodeURIComponent(location.hash.split("/")[3] ?? ""));

/** What is said above the tabs while the folder is on its way. */
const line = (page: Page) => page.locator(".copy-line");

/** Where somebody with agents and no coding tool is after "Create project". */
async function landed(page: Page): Promise<string> {
  await expect(page.locator("main h1")).toHaveText("New session");
  await expect(page.getByLabel("Message for a new session")).toBeVisible();
  return projectIn(page);
}

const stateOf = async (ws: Workspace, id: string) =>
  (await ws.call("project.get", { id })).workspace.state;

const pathOf = ({ workspace: { path } }: Project): string => {
  if (path === null || path === "purged") throw new Error("it has no path");
  return path.text;
};

/** What is in the folder that stands for the Trash. */
async function inTrash(ws: Workspace): Promise<string[]> {
  const trash = join(ws.goober.dir, "trash");
  return existsSync(trash) ? readdir(trash) : [];
}

interface Made {
  channel: string;
  /** The id of the repository, and its checkout. */
  repository: string;
  checkout: string;
}

/** A channel, and a repository that Goober has, with this setup. */
async function ready(
  ws: Workspace,
  setup: { setup_command?: string; copy_files?: string[] } = {},
): Promise<Made> {
  const { margo } = await ws.onboard();
  const { id: channel } = await ws.call("channel.create", {
    name: "Growth",
    agents: [margo],
  });
  const folder = await checkout(ws, "shop");
  const { repository } = await ws.call("repository.add", { main_path: folder });
  await ws.call("repository.set_setup", { id: repository.id, ...setup });
  return { channel, repository: repository.id, checkout: folder };
}

/** A project from that repository, made by another client. */
async function make(
  ws: Workspace,
  { channel, repository }: Made,
  name = "Gift cards",
  until = "ready",
): Promise<Project> {
  const { id } = await ws.call("project.create", {
    agent_reading: false,
    channel_id: channel,
    name,
    workspace: { kind: "worktree", repository_id: repository, setup: "run" },
  });
  await expect.poll(() => stateOf(ws, id)).toBe(until);
  return ws.call("project.get", { id });
}

async function nameIt(page: Page, name: string): Promise<void> {
  await page.getByLabel("Project name").fill(name);
}

/** Once the form knows the branches and the setup of the repository. */
async function known(page: Page, setup: string): Promise<void> {
  await expect(page.getByLabel("Start from")).toHaveValue(/^refs\/heads\//);
  await expect(command(page)).toHaveValue(setup);
}

test("project_from_repository: from a folder on the drive to a workspace that is ready", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.call("channel.create", { name: "Growth" });
  const folder = await checkout(ws, "shop");
  await git(folder, "branch", "release");
  const { page } = ws;

  await ws.open("projects", "new-project");
  await ws.folderDialog(folder);
  await button(page, "Add a repository").click();
  const repository = page.getByLabel("Repository", { exact: true });
  await expect(repository.locator("option")).toContainText([
    /shop.*, in .*shop/,
  ]);

  // What will be made follows what is typed, before anything is.
  const made = page.getByLabel("What Goober will make");
  await expect(page.getByLabel("Start from")).toHaveValue("refs/heads/main");
  await page.getByLabel("Start from").selectOption("refs/heads/release");
  await nameIt(page, "Gift cards");
  await expect(page.getByLabel("Branch", { exact: true })).toHaveValue(
    "goober/gift-cards",
  );
  await expect(made).toContainText("release");
  await expect(made).toContainText("goober/gift-cards");
  await expect(made).toContainText(
    join(ws.goober.dir, "workspaces/shop/gift-cards"),
  );
  await openSetup(page);
  await command(page).fill("echo ok");
  await button(page, "Create project").click();

  // The user is at work, and nothing is left of the line about the copy.
  const id = await landed(page);
  await expect.poll(() => stateOf(ws, id)).toBe("ready");
  await expect(line(page)).toHaveCount(0);
  await ws.open("projects", "project", id, "page");
  await expect(heading(page)).toHaveText("Gift cards");
  await expect(page.locator(".fact-branch")).toHaveText("goober/gift-cards");

  const project = await ws.call("project.get", { id });
  expect(project.workspace).toMatchObject({
    kind: "worktree",
    state: "ready",
    branch: { text: "goober/gift-cards" },
  });
  expect(await git(pathOf(project), "branch", "--show-current")).toBe(
    "goober/gift-cards",
  );
  // It was fast, and the output of it is there to read all the same.
  await expect(panel(page)).toHaveCount(0);
  await button(page, "Show the log").click();
  await expect(log(page)).toContainText("ok");
  expect(await violations(page)).toEqual([]);

  // A name that is taken is said before anything is sent.
  await ws.open("projects", "new-project");
  await nameIt(page, "gift CARDS");
  await expect(page.getByRole("alert")).toContainText(
    "already has a project with this name",
  );
  await nameIt(page, "a--b");
  await expect(page.getByRole("alert")).toContainText(
    "A folder gets this name",
  );
  await git(folder, "branch", "goober/taxes");
  await ws.open("projects");
  await ws.open("projects", "new-project");
  await nameIt(page, "Taxes");
  await expect(page.getByRole("alert")).toContainText(
    "There is a branch goober/taxes already.",
  );
});

test("project_from_repository: its page shows how it goes on, and stays when it is ready", async ({
  ws,
}) => {
  const go = join(ws.folders, "go");
  const made = await ready(ws, {
    setup_command: `echo begun; while [ ! -e '${go}' ]; do sleep 0.05; done; echo ok`,
  });
  const { page } = ws;
  await ws.open("projects", "new-project", made.channel);
  await nameIt(page, "Gift cards");
  await expect(command(page)).toHaveValue(/echo begun/);
  await button(page, "Create project").click();
  await landed(page);
  await expect(line(page)).toContainText("Setup is running.");
  await line(page).getByRole("link", { name: "See the log" }).click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "setup_running");
  await writeFile(go, "");
  await expect(panel(page)).toHaveAttribute("data-workspace", "ready");
  await expect(panel(page)).toContainText("The workspace is ready");
  await expect(log(page)).toContainText("ok");
  // There was nothing to copy, so it doesn't say that it did.
  await expect(panel(page).locator('[data-stop="done"]')).toHaveCount(2);
});

test("project_from_repository: whoever leaves while it is made stays where they go", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { page } = ws;
  await ws.open("projects", "new-project", made.channel);
  await nameIt(page, "Gift cards");
  await known(page, "");
  // In one go, so that git can't be faster.
  await button(page, "Create project").evaluate((create: HTMLElement) => {
    create.click();
    location.hash = "#/agents";
  });
  await expect(page.locator(".toast")).toContainText("has made Gift cards");
  await expect(heading(page)).toHaveText("Margo");
});

test("setup_cancel_retry_failed: stopped, failed with its log, and then with another command", async ({
  ws,
}) => {
  const made = await ready(ws, { setup_command: "echo begun; sleep 60" });
  const { page } = ws;
  await ws.open("projects", "new-project", made.channel);
  await nameIt(page, "Gift cards");
  await known(page, "echo begun; sleep 60");
  await button(page, "Create project").click();
  const id = await landed(page);
  await line(page).getByRole("link", { name: "See the log" }).click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "setup_running");
  await expect(log(page)).toContainText("begun");
  await expect(page.locator('[data-stop="now"]')).toContainText("sleep 60");
  await expect(panel(page)).toContainText("You can leave this page");
  // It goes on without anybody looking.
  await ws.open("projects");
  expect(await stateOf(ws, id)).toBe("setup_running");
  await ws.open("projects", "project", id, "page");
  await expect(log(page)).toContainText("begun");

  await button(page, "Stop setup").click();
  await expect(panel(page)).toContainText("Setup stopped");
  await expect(panel(page)).toContainText(
    "The workspace and its branch are fine",
  );
  await expect(log(page)).toContainText("begun");
  // It is still in the list, with its folder and branch.
  const tree = page.locator('[data-tour-part="nav-tree"]');
  await expect(tree).toContainText("Gift cards");
  const project = await ws.call("project.get", { id });
  expect(project.workspace.state).toBe("setup_failed");
  expect(existsSync(pathOf(project))).toBe(true);

  // Another command, which ends badly.
  await button(page, "Change the steps").click();
  await command(page).fill("echo trouble; false");
  await button(page, "Save setup").click();
  // What will run is on the screen before the button that runs it.
  await expect(panel(page).locator(".stops")).toContainText(
    "echo trouble; false",
  );
  await button(page, "Run setup again").click();
  await expect(panel(page).getByRole("alert")).toContainText(
    "It ended with code 1.",
  );
  await expect(panel(page)).toContainText("Setup didn't finish");
  await expect(log(page)).toContainText("trouble");
  await expect(log(page)).not.toContainText("begun");
  expect(await violations(page)).toEqual([]);

  await button(page, "Change the steps").click();
  await command(page).fill("echo fixed");
  await button(page, "Save setup").click();
  await button(page, "Run setup again").click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "ready");
  await expect(log(page)).toContainText("fixed");
  expect(await stateOf(ws, id)).toBe("ready");
});

test("setup_fails_twice: two failures without anything seen in between are told apart", async ({
  ws,
}) => {
  const made = await ready(ws, { setup_command: "echo first; (exit 3)" });
  const { page } = ws;
  await ws.open("projects", "new-project", made.channel);
  await nameIt(page, "Gift cards");
  await known(page, "echo first; (exit 3)");
  await button(page, "Create project").click();
  const made_id = await landed(page);
  // Where the user is it says so as well, with the way to what happened.
  await expect(line(page)).toContainText("Setup didn't finish.");
  await line(page).getByRole("link", { name: "See what happened" }).click();
  const reason = panel(page).getByRole("alert");
  await expect(reason).toContainText("It ended with code 3.");
  const project = await ws.call("project.get", { id: made_id });
  const { id, repository_id } = project.workspace;
  const { details } = await ws.call("repository.set_setup", {
    id: repository_id ?? "",
    setup_command: "echo second; (exit 4)",
    copy_files: [],
  });

  // The window is busy until the next attempt is over.
  const busy = page.evaluate(() => {
    const end = performance.now() + 4_000;
    while (performance.now() < end);
  });
  const begun = await ws.goober.call("workspace.setup_retry", {
    id,
    setup: "run",
    setup_command_id: details.setup_command_id,
  });
  expect(begun).toHaveProperty("result");
  await busy;
  await expect(reason).toContainText("It ended with code 4.");
  await expect(log(page)).toContainText("second");
  await expect(log(page)).not.toContainText("first");
});

test("folder_label: a project in a folder says that it isn't isolated", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.call("channel.create", { name: "Growth" });
  const folder = await ws.folder("notes");
  const { page } = ws;
  await ws.open("projects", "new-project");
  await page.getByRole("radio", { name: "A folder" }).check();
  await expect(page.getByLabel("What Goober will use")).toContainText(
    "Folder, not isolated",
  );
  await ws.folderDialog(folder);
  await button(page, "Choose folder").click();
  await expect(page.getByLabel("Project name")).toHaveValue("notes");
  await nameIt(page, "Notes");
  await button(page, "Create project").click();
  // There is nothing to make first, so the first session can begin.
  await expect(page.locator("main h1")).toHaveText("New session");
  await ws.open("projects", "project", await projectIn(page), "page");
  await expect(heading(page)).toHaveText("Notes");
  await expect(page.getByText("Folder, not isolated")).toBeVisible();
  await expect(page.locator(".branch-track")).toHaveCount(0);
});

/** Something of each kind that a removal has to tell about. */
async function fill(path: string): Promise<void> {
  await appendFile(join(path, "page.txt"), "two\n");
  await writeFile(join(path, "draft.txt"), "new\n");
  await mkdir(join(path, "node_modules/some/package"), { recursive: true });
  await writeFile(join(path, "node_modules/some/package/index.js"), "");
  await writeFile(join(path, "node_modules/other.js"), "");
  await writeFile(join(path, "commit.txt"), "x\n");
  await git(path, "add", "commit.txt");
  await git(path, "commit", "-q", "-m", "Not pushed");
}

test("remove_dialog_report: what is only there is seen first, and then it goes to the Trash", async ({
  ws,
}) => {
  const made = await ready(ws, { copy_files: [".env"] });
  const project = await make(ws, made);
  const path = pathOf(project);
  await fill(path);
  await writeFile(join(path, ".env"), "PORT=2\n");
  const { page } = ws;
  const { id } = project;

  await ws.open("projects", "project", id, "page");
  await button(page, "Move workspace to the Trash").click();
  await expect(dialog(page)).toContainText(
    "Moves the folder to the Trash. Nothing is deleted. Put it back to restore it.",
  );
  await expect(group(page, "changed")).toContainText("1 file");
  await expect(group(page, "changed")).toContainText("page.txt");
  await expect(group(page, "untracked")).toContainText("draft.txt");
  // A folder is one line, whatever is in it.
  await expect(group(page, "ignored")).toContainText("2 items");
  await expect(group(page, "ignored").locator("li")).toHaveText([
    ".env",
    "node_modules/",
  ]);
  await expect(group(page, "branch_commit")).toContainText("1 commit");
  await expect(group(page, "branch_commit")).toContainText("Not pushed");
  await expect(dialog(page)).toContainText("Staying put: the branch");
  expect(await violations(page)).toEqual([]);

  // Nothing happens before the user says that they have looked.
  const move = dialog(page).getByRole("button", { name: "Move to the Trash" });
  await expect(move).toBeDisabled();
  await dialog(page).getByRole("button", { name: "Keep it" }).click();
  await expect(dialog(page)).toHaveCount(0);
  expect(existsSync(join(path, "draft.txt"))).toBe(true);
  expect(await inTrash(ws)).toEqual([]);

  await button(page, "Move workspace to the Trash").click();
  await expect(move).toBeDisabled();
  await tick(page).check();
  await expect(move).toBeEnabled();
  await move.click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "trashed");
  await expect(panel(page)).toContainText("The workspace is in the Trash");
  expect(existsSync(path)).toBe(false);
  const [trashed = "", ...more] = await inTrash(ws);
  expect(more).toEqual([]);
  const there = join(ws.goober.dir, "trash", trashed);
  expect(await readFile(join(there, ".env"), "utf8")).toBe("PORT=2\n");
  expect(await readFile(join(there, "page.txt"), "utf8")).toBe("one\ntwo\n");
  // The branch stays, and the user's own checkout is as it was.
  await git(made.checkout, "rev-parse", "goober/gift-cards");
  expect(await readFile(join(made.checkout, ".env"), "utf8")).toBe("PORT=1\n");
  expect(await violations(page)).toEqual([]);

  await button(page, "Put it back").click();
  await expect(panel(page)).toHaveCount(0);
  await expect(page.locator("[data-outcome]")).toContainText(
    "The folder is back",
  );
  expect(await readFile(join(path, ".env"), "utf8")).toBe("PORT=2\n");
  expect(await readFile(join(path, "page.txt"), "utf8")).toBe("one\ntwo\n");
  expect(await inTrash(ws)).toEqual([]);
});

const ABOUT_GIT =
  "A program that ran in this folder could have made git miss some changes. Those would go to the Trash with the folder.";
const ABOUT_FILTERS =
  "Files that a filter manages, such as Git LFS, can be listed without having changed.";

test("report_sentence: every report says what git can have missed", async ({
  ws,
}) => {
  const project = await make(ws, await ready(ws));
  const { page } = ws;
  const about = dialog(page).getByText(ABOUT_GIT, { exact: true });
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Move workspace to the Trash").click();
  // Without anything in it, and with something.
  await expect(dialog(page)).toContainText("Nothing in this folder exists");
  await expect(about).toHaveCount(1);
  await dialog(page).getByRole("button", { name: "Keep it" }).click();
  await expect(dialog(page)).toHaveCount(0);
  await appendFile(join(pathOf(project), "page.txt"), "two\n");
  await button(page, "Move workspace to the Trash").click();
  await expect(group(page, "changed")).toContainText("page.txt");
  await expect(about).toHaveCount(1);
  // The long form of it is in the docs.
  const docs = join(import.meta.dirname, "../../docs/SECURITY.md");
  expect((await readFile(docs, "utf8")).replace(/\s+/g, " ")).toContain(
    "Git trusts its own record of the files in this folder",
  );
});

test("report_filters_sentence_once: a file can be listed only because of a filter", async ({
  ws,
}) => {
  const { page } = ws;
  const made = await ready(ws);
  const plain = await make(ws, made, "Plain");
  await writeFile(join(pathOf(plain), "draft.txt"), "mine\n");
  // No computer has settings for a filter of this name. Small letters in the
  // folder are capital ones in the repository.
  const filter = "filter.goober-tests-own";
  await git(made.checkout, "config", `${filter}.clean`, "tr a-z A-Z");
  await git(made.checkout, "config", `${filter}.smudge`, "tr A-Z a-z");
  const attributes = join(made.checkout, ".gitattributes");
  await writeFile(attributes, "*.bin filter=goober-tests-own\n");
  // More than a list may have that is open by itself otherwise.
  const names = ["a", "b", "c", "d", "e", "f"].map((name) => `${name}.bin`);
  for (const name of names)
    await writeFile(join(made.checkout, name), "a picture\n");
  await git(made.checkout, "add", ".");
  await git(made.checkout, "commit", "-q", "-m", "Pictures");
  const project = await make(ws, made);
  // Every one is saved again just as it was.
  for (const name of names) {
    const file = join(pathOf(project), name);
    expect(await readFile(file, "utf8")).toBe("a picture\n");
    await writeFile(`${file}.new`, "a picture\n");
    await rename(`${file}.new`, file);
  }
  // No filter has anything to do with this one.
  await writeFile(join(pathOf(project), "draft.txt"), "mine\n");
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Move workspace to the Trash").click();
  await expect(group(page, "untracked")).toContainText("draft.txt");
  await expect(group(page, "changed").locator("li")).toHaveText(names);
  await expect(group(page, "changed").getByText(ABOUT_FILTERS)).toBeVisible();
  await expect(dialog(page).getByText(ABOUT_FILTERS)).toHaveCount(1);
  expect(await violations(page)).toEqual([]);
  await dialog(page).getByRole("button", { name: "Keep it" }).click();
  await expect(dialog(page)).toHaveCount(0);

  // The settings are the same here, but there is no changed file to explain.
  const { id } = plain.workspace;
  const report = await ws.call("workspace.report", { id });
  expect(report.filters_off).toBe(true);
  await ws.open("projects", "project", plain.id, "page");
  await button(page, "Move workspace to the Trash").click();
  await expect(group(page, "untracked")).toContainText("draft.txt");
  await expect(dialog(page).getByText(ABOUT_FILTERS)).toHaveCount(0);
});

test("staged_state_line: both dialogs say that what was staged is lost, and it is", async ({
  ws,
}) => {
  const line =
    "When the folder goes to the Trash and comes back, git has forgotten which changes were staged.";
  const made = await ready(ws);
  const project = await make(ws, made);
  const path = pathOf(project);
  await appendFile(join(path, "page.txt"), "two\n");
  await git(path, "add", "page.txt");
  expect(await git(path, "diff", "--cached", "--name-only")).toBe("page.txt");
  const { page } = ws;
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Move workspace to the Trash").click();
  await expect(dialog(page)).toContainText(line);
  await tick(page).check();
  await dialog(page).getByRole("button", { name: "Move to the Trash" }).click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "trashed");
  await button(page, "Rebuild").click();
  await expect(dialog(page)).toContainText(line);
  await dialog(page).getByRole("button", { name: "Not now" }).click();
  await button(page, "Put it back").click();
  await expect(page.locator("[data-outcome]")).toContainText(
    "What was staged isn't staged any more.",
  );
  expect(await git(path, "diff", "--cached", "--name-only")).toBe("");
  expect(await git(path, "diff", "--name-only")).toBe("page.txt");
});

test("remove_dialog_report: a folder of the user's own is only let go of", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { project } = await ws.project([margo]);
  const file = join(ws.folders, "shop/page.txt");
  await writeFile(file, "mine\n");
  const { page } = ws;
  await ws.open("projects", "project", project, "settings");
  await button(page, "Let go of this folder").click();
  await expect(dialog(page)).toContainText("Every file stays where it is");
  await expect(dialog(page)).not.toContainText("Moves the folder");
  await dialog(page).getByRole("button", { name: "Let go" }).click();
  await expect(dialog(page)).toHaveCount(0);
  await expect.poll(() => stateOf(ws, project)).toBe("forgotten");
  expect(await readFile(file, "utf8")).toBe("mine\n");
  expect(await inTrash(ws)).toEqual([]);
});

test("remove_dialog_report: what changed meanwhile is said, and asked about again", async ({
  ws,
}) => {
  const made = await ready(ws);
  const project = await make(ws, made);
  const path = pathOf(project);
  await writeFile(join(path, "draft.txt"), "new\n");
  const { page } = ws;
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Move workspace to the Trash").click();
  await tick(page).check();
  // After the user has looked, and before they say yes.
  await writeFile(join(path, "late.txt"), "late\n");
  const move = dialog(page).getByRole("button", { name: "Move to the Trash" });
  await move.click();
  const changed = dialog(page).getByRole("alert");
  await expect(changed).toContainText("nothing was moved");
  await expect(changed).toContainText("1 item then, 2 items now");
  await expect(changed).toContainText("New: late.txt");
  await expect(group(page, "untracked")).toContainText("late.txt");
  expect(await inTrash(ws)).toEqual([]);
  expect(await stateOf(ws, project.id)).toBe("ready");
  // The tick was for the other report.
  await expect(tick(page)).not.toBeChecked();
  await expect(move).toBeDisabled();
  await tick(page).check();

  // The same lists, and another text in one of the files.
  await writeFile(join(path, "late.txt"), "later, and longer\n");
  await move.click();
  await expect(changed).toContainText("something in one of these files is not");
  await expect(move).toBeDisabled();
  await tick(page).check();
  await move.click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "trashed");
  expect(await inTrash(ws)).toHaveLength(1);
});

test("remove_dialog_report: what can't be looked at is never said to be nothing", async ({
  ws,
}) => {
  const made = await ready(ws);
  const project = await make(ws, made);
  const closed = join(pathOf(project), "closed");
  await mkdir(closed);
  await writeFile(join(closed, "x"), "");
  await chmod(closed, 0o000);
  const { page } = ws;
  try {
    await ws.open("projects", "project", project.id, "page");
    await button(page, "Move workspace to the Trash").click();
    const unsure = dialog(page).locator('[data-checked="false"]');
    await expect(unsure.first()).toContainText("Could not check");
    await expect(unsure.first()).toContainText("there may be more here");
    await expect(dialog(page)).not.toContainText("Nothing in this folder");
    await expect(
      dialog(page).getByRole("button", { name: "Move to the Trash" }),
    ).toBeDisabled();
  } finally {
    await chmod(closed, 0o700);
  }
});

test("remove_dialog_report: while something runs there, it says what", async ({
  ws,
}) => {
  const made = await ready(ws);
  const project = await make(ws, made);
  const { page } = ws;
  const { id: terminal } = await ws.call("terminal.spawn", {
    project_id: project.id,
    argv: ["/bin/cat"],
    cols: 80,
    rows: 24,
  });
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Move workspace to the Trash").click();
  // Before the user has looked at anything, and with the way there.
  const there = button(page, "Open the terminal");
  await expect(there).toBeVisible();
  await expect(dialog(page)).toContainText("1 terminal is open");
  // There is nothing to look at, so there is nothing to tick.
  await expect(dialog(page)).toContainText("Nothing in this folder exists");
  const move = dialog(page).getByRole("button", { name: "Move to the Trash" });
  await move.click();
  await expect(dialog(page).getByRole("alert")).toContainText(
    "A terminal is open in this workspace",
  );
  expect(await inTrash(ws)).toEqual([]);
  expect(existsSync(pathOf(project))).toBe(true);
  await ws.call("terminal.close", { id: terminal });
  await expect(there).toHaveCount(0);
  await move.click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "trashed");
});

test("remove_dialog_report: the terminal that is in the way opens in a session", async ({
  ws,
}) => {
  const project = await make(ws, await ready(ws));
  const { page } = ws;
  // Nobody has looked at this one yet, so it isn't the one that was used last.
  const { id: session } = await ws.call("session.create", {
    project_id: project.id,
  });
  const { id: terminal } = await ws.call("terminal.spawn", {
    project_id: project.id,
    argv: ["/bin/cat"],
    cols: 80,
    rows: 24,
  });
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Move workspace to the Trash").click();
  await button(page, "Open the terminal").click();
  await expect(
    page.getByRole("tab", { name: "Terminal 1", selected: true }),
  ).toBeVisible();
  await expect(page).toHaveURL(
    new RegExp(`/session/${session}/terminal/${terminal}$`),
  );
});

test("missing_recover_forget: back where it was, anew from its branch, or given up", async ({
  ws,
}) => {
  const made = await ready(ws, {
    copy_files: [".env"],
    setup_command: "echo again",
  });
  const project = await make(ws, made);
  const path = pathOf(project);
  await fill(path);
  const { page } = ws;
  const { id } = project;

  // Moved away, and noticed when the page opens.
  await rename(path, `${path}-away`);
  await ws.open("projects", "project", id, "page");
  await expect(panel(page)).toHaveAttribute("data-workspace", "missing");
  await expect(panel(page)).toContainText("This workspace's folder is gone");
  await expect(panel(page)).toContainText("everything you committed are safe");
  await expect(page.locator(".branch-track")).toHaveAttribute("data-gone");
  expect(await violations(page)).toEqual([]);
  await button(page, "Check again").click();
  await expect(panel(page).getByRole("alert")).toContainText("doesn't find");
  await rename(`${path}-away`, path);
  await button(page, "Check again").click();
  await expect(panel(page)).toHaveCount(0);
  expect(await readFile(join(path, "draft.txt"), "utf8")).toBe("new\n");

  // Gone for good. The question says what can't come back, and so does the end.
  await rm(path, { recursive: true });
  await ws.open("projects");
  await ws.open("projects", "project", id, "page");
  await button(page, "Rebuild").click();
  await expect(dialog(page)).toContainText(
    "Changes that weren't committed, new files that git didn't know, and ignored files can't come back",
  );
  // The whole command, by the branch it would run on.
  const setup = dialog(page).getByLabel("Setup of a new folder");
  await expect(setup).toContainText("goober/gift-cards");
  await expect(setup).toContainText("echo again");
  expect(await violations(page)).toEqual([]);
  await dialog(page).getByRole("button", { name: "Rebuild" }).click();
  await expect(page.locator("[data-outcome]")).toContainText(
    "There is a new folder",
  );
  await expect(page.locator("[data-outcome]")).toContainText(
    "Not in it: changes that weren't committed, new files that git didn't know, and ignored files",
  );
  await expect(log(page)).toContainText("again");
  await expect.poll(() => stateOf(ws, id)).toBe("ready");
  expect((await readdir(path)).sort()).toEqual([
    ".env",
    ".git",
    ".gitignore",
    "commit.txt",
    "page.txt",
  ]);
  expect(await readFile(join(path, "page.txt"), "utf8")).toBe("one\n");

  // Given up. The branch and everything in the checkout stay.
  await rm(path, { recursive: true });
  await ws.open("projects");
  await ws.open("projects", "project", id, "page");
  await button(page, "Forget it").click();
  await expect(dialog(page)).toContainText("there is no way back");
  await dialog(page).getByRole("button", { name: "Forget it" }).click();
  await expect(page.locator('[data-outcome="forgotten"]')).toBeVisible();
  expect(await ws.call("project.get", { id })).toMatchObject({
    state: "closed",
    workspace: { state: "forgotten" },
  });
  await git(made.checkout, "rev-parse", "goober/gift-cards");
});

test("missing_recover_forget: from the Trash by hand, and when it isn't in there any more", async ({
  ws,
}) => {
  const made = await ready(ws);
  const project = await make(ws, made);
  const path = pathOf(project);
  await writeFile(join(path, "draft.txt"), "new\n");
  const { page } = ws;
  const trash = join(ws.goober.dir, "trash");
  const remove = async () => {
    await button(page, "Move workspace to the Trash").click();
    await tick(page).check();
    await dialog(page)
      .getByRole("button", { name: "Move to the Trash" })
      .click();
    await expect(panel(page)).toHaveAttribute("data-workspace", "trashed");
    const [name = ""] = await readdir(trash);
    return join(trash, name);
  };
  await ws.open("projects", "project", project.id, "page");

  // The user drags it back. Then it isn't in the Trash, and that is no trouble.
  await rename(await remove(), path);
  await button(page, "Put it back").click();
  await expect(panel(page).getByRole("alert")).toContainText(
    "If you have put the folder back yourself, choose Rebuild, and Goober takes it as it is.",
  );
  await button(page, "Rebuild").click();
  await expect(dialog(page)).toContainText(
    "The old folder then stays in the Trash",
  );
  await dialog(page).getByRole("button", { name: "Rebuild" }).click();
  await expect(panel(page)).toHaveCount(0);
  await expect(page.locator("[data-outcome]")).toContainText(
    "Its files are as they were",
  );
  expect(await readFile(join(path, "draft.txt"), "utf8")).toBe("new\n");

  // Somebody empties the Trash. The branch is what is left, and a commit that
  // was on none got one.
  await git(path, "checkout", "-q", "--detach");
  await git(path, "commit", "-q", "--allow-empty", "-m", "Loose");
  await rm(await remove(), { recursive: true });
  const rescued = `goober/rescued/${project.workspace.id}`;
  await expect(page.locator("[data-outcome]")).toContainText(rescued);
  expect(await git(made.checkout, "log", "-1", "--format=%s", rescued)).toBe(
    "Loose",
  );
  await button(page, "Put it back").click();
  await expect(panel(page).getByRole("alert")).toContainText(
    "isn't in the Trash any more",
  );
  await button(page, "Rebuild").click();
  await dialog(page).getByRole("button", { name: "Rebuild" }).click();
  await expect(page.locator("[data-outcome]")).toContainText(
    "There is a new folder",
  );
  expect(existsSync(join(path, "draft.txt"))).toBe(false);
  expect(existsSync(join(path, "page.txt"))).toBe(true);
});

test("project_page_replaced: a project goes on in its session, and its page is there for its folder", async ({
  ws,
}) => {
  const made = await ready(ws);
  const project = await make(ws, made);
  const { id } = project;
  const { id: session } = await ws.call("session.create", {
    project_id: id,
    title: "Card designs",
  });
  await ws.call("repository.set_setup", {
    id: made.repository,
    setup_command: "exit 3",
  });
  const failed = await make(ws, made, "Taxes", "setup_failed");
  await ws.call("session.create", { project_id: failed.id, title: "Rates" });
  const { page } = ws;
  const tree = page.locator('[data-tour-part="nav-tree"]');
  const row = (name: string) =>
    tree.getByRole("link", { name, exact: true }).click();
  const hash = () => page.evaluate(() => location.hash);
  const actions = () => panel(page).getByRole("button").allTextContents();

  // Its folder is fine, so a click goes on with what was talked about.
  await ws.open("projects");
  await row("Gift cards");
  await expect.poll(hash).toBe(`#/projects/session/${session}`);
  // From there its name leads to its page: sessions, folder and branch, settings.
  const toPage = page
    .getByRole("navigation", { name: "Where you are" })
    .getByRole("link", { name: "Gift cards" });
  await toPage.click();
  await expect(heading(page)).toHaveText("Gift cards");
  await expect(panel(page)).toHaveCount(0);
  const main = page.getByRole("main");
  await expect(main).toContainText(pathOf(project));
  await expect(main).toContainText("goober/gift-cards");
  await expect(main.getByRole("link", { name: /^Card designs/ })).toBeVisible();
  await main.getByRole("link", { name: "Settings" }).click();
  await expect.poll(hash).toBe(`#/projects/project/${id}/settings`);
  // And its sessions are in the sidebar and in the search.
  await page.keyboard.press("Meta+K");
  await expect(page.getByRole("combobox", { name: "Search" })).toBeFocused();
  await page.keyboard.type("Card designs");
  await page
    .getByRole("option", { name: /Card designs/ })
    .first()
    .click();
  await expect.poll(hash).toBe(`#/projects/session/${session}`);

  // A setup that failed is the first thing to look at, also with a session.
  await row("Taxes");
  await expect(panel(page).getByRole("heading", { level: 2 })).toHaveText(
    "Setup didn't finish",
  );
  expect(await actions()).toEqual([
    "Run setup again",
    "Change the steps",
    "Use it as it is",
  ]);

  // Without its folder one can still talk, and the page has the ways out.
  await rename(pathOf(project), `${pathOf(project)}-away`);
  await ws.call("workspace.check", { id: project.workspace.id });
  await expect.poll(() => stateOf(ws, id)).toBe("missing");
  await row("Gift cards");
  await expect.poll(hash).toBe(`#/projects/session/${session}`);
  await toPage.click();
  await expect(panel(page).getByRole("heading", { level: 2 })).toHaveText(
    "This workspace's folder is gone",
  );
  await expect(panel(page).getByRole("heading", { level: 3 })).toHaveText([
    "Rebuild it from its branch",
    "I've put it back",
    "Forget this folder",
  ]);
  expect(await actions()).toEqual(["Rebuild", "Check again", "Forget it"]);
  await rename(`${pathOf(project)}-away`, pathOf(project));
  // Goober can notice by itself while the pointer is on its way.
  await button(page, "Check again")
    .click({ timeout: 5000 })
    .catch(async (error) => {
      if ((await panel(page).count()) > 0) throw error;
    });
  await expect(panel(page)).toHaveCount(0);

  await button(page, "Move workspace to the Trash").click();
  await dialog(page).getByRole("button", { name: "Move to the Trash" }).click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "trashed");
  await row("Gift cards");
  await expect.poll(hash).toBe(`#/projects/session/${session}`);
  await toPage.click();
  await expect(panel(page).getByRole("heading", { level: 2 })).toHaveText(
    "The workspace is in the Trash",
  );
  expect(await actions()).toEqual(["Put it back", "Rebuild", "Forget it"]);
  await button(page, "Put it back").click();
  await expect(panel(page)).toHaveCount(0);
  await expect.poll(() => stateOf(ws, id)).toBe("ready");
});

test("setup_text_user_entered: what is stored is what was typed, and nothing else", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.onboard();
  await ws.call("channel.create", { name: "Growth" });
  const folder = await checkout(ws, "shop");
  // Everything that other tools would take a setup from.
  for (const [name, text] of [
    ["setup.sh", "echo from-a-file"],
    ["package.json", '{"scripts":{"setup":"echo from-a-file"}}'],
    [".worktreeinclude", ".env"],
    [".goober.json", '{"setup":"echo from-a-file"}'],
  ] as const)
    await writeFile(join(folder, name), text);
  await git(folder, "add", ".");
  await git(folder, "commit", "-q", "-m", "Files");

  await ws.folderDialog(folder);
  await ws.open("settings", "workspaces");
  await button(page, "Add a repository").click();
  await expect(page.getByText(ABOUT_SETUP)).toBeVisible();
  await expect(command(page)).toHaveValue("");
  await expect(files(page)).toHaveValue("");
  await ws.open("projects", "new-project");
  await openSetup(page);
  await expect(command(page)).toHaveValue("");
  await expect(files(page)).toHaveValue("");
  await expect(page.getByText(ABOUT_SETUP)).toBeVisible();

  const { items } = await ws.call("repository.list", {});
  const id = items[0]?.id ?? "";
  const stored = async () => {
    const { setup_command, copy_files } = await ws.call("repository.get", {
      id,
    });
    return [setup_command, copy_files];
  };
  expect(await stored()).toEqual([null, []]);
  const typed =
    "  pnpm install --frozen-lockfile &&\n\techo 'two  spaces' # 漢字 ";
  await ws.open("settings", "workspaces", "repository", id);
  await command(page).fill(typed);
  // Each path is looked at while it is typed.
  const list = page.getByRole("list", { name: "Files to copy" });
  await files(page).fill(".env\npage.txt\n../outside\ngone.env\nfolder");
  await expect(list.getByRole("listitem")).toContainText([
    ".env Can be copied",
    "Git doesn't ignore this file",
    "isn't a file inside the repository",
    "There is no such file",
    "There is no such file",
  ]);
  expect(await stored()).toEqual([null, []]);
  await button(page, "Save setup").click();
  await expect(page.locator(".problem")).toContainText(
    "Git doesn't ignore this file",
  );
  // All of it or nothing, and what was typed is still there.
  expect(await stored()).toEqual([null, []]);
  await expect(command(page)).toHaveValue(typed);
  await files(page).fill(".env\n\n");
  await button(page, "Save setup").click();
  await expect(page.getByText("Saved.", { exact: true })).toBeVisible();
  expect(await stored()).toEqual([typed, [".env"]]);

  // Somebody hides something in a command that is copied from a page.
  const odd = "echo safe\u{202e}\u{200b}; rm x";
  await command(page).fill(odd);
  await expect(page.getByRole("status")).toContainText([
    "echo safe<U+202E><U+200B>; rm x",
  ]);
  await button(page, "Save setup").click();
  await expect(page.getByRole("alert")).toContainText(
    "characters in it that hide or reorder text",
  );
  await expect(command(page)).toBeVisible();
  expect(await stored()).toEqual([typed, [".env"]]);
  expect(await violations(page)).toEqual([]);
});

test("setup_text_user_entered: what runs is what is on the screen", async ({
  ws,
}) => {
  const made = await ready(ws, { setup_command: "echo first" });
  const { page } = ws;
  await ws.open("projects", "new-project", made.channel);
  await nameIt(page, "Gift cards");
  await expect(command(page)).toHaveValue("echo first");
  // Another window changes it while somebody types here. What they typed is what
  // they see, so that counts.
  await known(page, "echo first");
  await expect(
    page.getByText(/^Runs echo first\. You wrote this/),
  ).toBeVisible();
  await openSetup(page);
  await command(page).fill("echo mine");
  await ws.call("repository.set_setup", {
    id: made.repository,
    setup_command: "echo theirs",
  });
  await button(page, "Create project").click();
  const mine = await landed(page);
  await expect.poll(() => stateOf(ws, mine)).toBe("ready");
  await ws.open("projects", "project", mine, "page");
  await button(page, "Show the log").click();
  await expect(log(page)).toContainText("mine");
  await expect(log(page)).not.toContainText("theirs");

  // Left out: the files come, and the command does not run.
  await ws.call("repository.set_setup", {
    id: made.repository,
    setup_command: "touch ran",
    copy_files: [".env"],
  });
  await ws.open("projects", "new-project", made.channel);
  await nameIt(page, "Taxes");
  await known(page, "touch ran");
  await openSetup(page);
  await page.getByRole("radio", { name: "Skip" }).check();
  const slow = await SlowGit.hold(ws, made.checkout);
  await button(page, "Create project").click();
  await landed(page);
  await line(page).getByRole("link", { name: "Details" }).click();
  await expect(heading(page)).toHaveText("Taxes");
  await slow.works();
  await expect(panel(page)).toHaveAttribute("data-workspace", "ready");
  await expect(panel(page).locator(".stops")).toContainText("You left it out");
  const path = pathOf(
    await ws.call("project.get", { id: await projectIn(page) }),
  );
  expect(existsSync(join(path, "ran"))).toBe(false);
  expect(existsSync(join(path, ".env"))).toBe(true);
});

test("a setup can print anything, and it is only text here", async ({ ws }) => {
  const made = await ready(ws);
  const { page } = ws;
  // Built from a file, because a command may not have such characters in it.
  const odd = [
    "\x1b]0;renamed\x07",
    "\x1b]52;c;aGFja2Vk\x07",
    "\x1b]8;;https://evil.example/\x07click\x1b]8;;\x07\n",
    "\x1b[31mred\x1b[0m \x1b[6n\x1b[2J\x1b[H\n",
    "<img src=x onerror=alert(1)><b>bold</b>\n",
    "a\u{202e}b\n10%\r100%\n",
  ].join("");
  const file = join(ws.folders, "odd.txt");
  await writeFile(file, odd);
  await ws.call("repository.set_setup", {
    id: made.repository,
    setup_command: `cat '${file}'`,
  });
  const project = await make(ws, made);
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Show the log").click();
  await expect(log(page).locator("pre")).toHaveText(
    "click\nred \n<img src=x onerror=alert(1)><b>bold</b>\na<U+202E>b\n100%\n",
    { useInnerText: true },
  );
  await expect(log(page).locator("a, img, b")).toHaveCount(0);
  expect(await page.title()).toBe("Goober");
});

test("isolation_notice: what separate means, and the command by the branch it runs on", async ({
  ws,
}) => {
  const long = `${"pnpm install && ".repeat(30)}echo the-end`;
  const made = await ready(ws, { setup_command: long });
  await git(made.checkout, "branch", "develop");
  const { page } = ws;
  const tree = () => page.locator("main").ariaSnapshot();
  await ws.open("projects", "new-project", made.channel);
  await page.getByLabel("Start from").selectOption("refs/heads/develop");
  const field = page.getByLabel("Run this on develop");
  await expect(field).toHaveValue(long);
  // None of it is out of sight.
  expect(
    await field.evaluate((at) => at.scrollHeight <= at.clientHeight + 2),
  ).toBe(true);
  const form = await tree();
  expect(form).toContain(NOT_A_SANDBOX);
  expect(form).toContain("Run this on develop");
  expect(form).toContain("the-end");
  expect(form).toContain('group "Setup command"');
  expect(form).toContain('radio "Run" [checked]');
  expect(form).toContain('radio "Skip"');
  await page.getByRole("radio", { name: "A folder" }).check();
  expect(await tree()).not.toContain("not a sandbox");

  await ws.call("repository.set_setup", {
    id: made.repository,
    setup_command: "",
  });
  const project = await make(ws, made);
  await ws.open("projects", "project", project.id, "page");
  await expect(page.getByText("goober/gift-cards").first()).toBeVisible();
  expect(await tree()).toContain(NOT_A_SANDBOX);
});

test("workspaces_a11y_tokens: every screen, and everything by keyboard", async ({
  ws,
}) => {
  const made = await ready(ws, {
    setup_command: "echo ok",
    copy_files: [".env"],
  });
  const { page } = ws;
  const project = await make(ws, made);
  await fill(pathOf(project));
  await ws.call("repository.set_setup", {
    id: made.repository,
    setup_command: "echo broken; exit 3",
  });
  const failed = await make(ws, made, "Taxes", "setup_failed");
  for (const address of [
    ["projects", "new-project"],
    ["projects", "project", project.id, "page"],
    ["projects", "project", project.id, "settings"],
    ["projects", "project", failed.id, "page"],
    ["settings", "workspaces"],
    ["settings", "workspaces", "repository", made.repository],
  ]) {
    await ws.open(...address);
    if (address.includes("new-project")) await openSetup(page);
    // Everything that is asked for is there.
    if (address.includes("new-project") || address.includes("settings"))
      await expect(
        page.getByLabel(/^(Run this|Keep new)|minutes/).first(),
      ).toBeVisible();
    if (address[2] === failed.id)
      await expect(log(page)).toContainText("broken");
    expect(await violations(page), address.join("/")).toEqual([]);
    await expectReachable(page);
  }

  // The whole way to the Trash and back without a mouse.
  await ws.open("projects", "project", project.id, "page");
  await button(page, "Move workspace to the Trash").focus();
  await page.keyboard.press("Enter");
  await expect(dialog(page).getByRole("heading")).toBeFocused();
  await expect(group(page, "changed")).toBeVisible();
  // The box comes after everything it is about.
  for (let presses = 0; presses < 20; presses++) {
    await page.keyboard.press("Tab");
    if (await tick(page).evaluate((at) => at === document.activeElement)) break;
  }
  await page.keyboard.press("Space");
  await expect(tick(page)).toBeChecked();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(panel(page)).toHaveAttribute("data-workspace", "trashed");
  // As long as it is there, nothing behind it can be reached.
  await expect(dialog(page)).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);
  await button(page, "Put it back").focus();
  await page.keyboard.press("Enter");
  await expect(panel(page)).toHaveCount(0);

  // A narrow window, and large text.
  for (const [width, scale] of [
    [480, 1],
    [1440, 2],
  ] as const) {
    await page.setViewportSize({ width, height: 800 });
    await page.evaluate((scale) => {
      const { style } = document.documentElement;
      style.setProperty("--text-scale", String(scale));
    }, scale);
    for (const address of [
      ["projects", "new-project"],
      ["projects", "project", failed.id, "page"],
      ["settings", "workspaces", "repository", made.repository],
    ]) {
      await ws.open(...address);
      const wide = await page.evaluate(() =>
        [...document.querySelectorAll(".screen")].some(
          (each) => each.scrollWidth > each.clientWidth,
        ),
      );
      expect(wide, `${width} x${scale} ${address.join("/")}`).toBe(false);
    }
  }
});

test("workspace_findings_ui: use it anyway, and a terminal opens there", async ({
  ws,
}) => {
  const made = await ready(ws, { setup_command: "echo broken; exit 3" });
  const project = await make(ws, made, "Taxes", "setup_failed");
  const { page } = ws;
  await ws.open("projects", "project", project.id, "page");
  await expect(panel(page).getByRole("alert")).toContainText("with code 3");
  // Nothing opens there as long as the setup has failed.
  const spawn = {
    project_id: project.id,
    argv: ["/bin/cat"],
    cols: 80,
    rows: 24,
  };
  expect(await ws.goober.call("terminal.spawn", spawn)).toMatchObject({
    error: { code: "workspace_not_ready" },
  });
  await button(page, "Use it as it is").click();
  await expect(panel(page)).toHaveAttribute("data-workspace", "ready");
  await expect(panel(page).locator(".stops")).toContainText("You left it out");
  await page.evaluate((id) => {
    location.hash = `#/terminals/${id}`;
  }, project.id);
  // The old address of its terminals leads to where they are tabs now.
  await button(page, "New tab").click();
  await page.getByRole("menuitem", { name: "Terminal", exact: true }).click();
  // Beside the tab of the session.
  await expect(page.getByRole("tab")).toHaveCount(2);
  await expect(page.locator(".terminal-pane:visible")).toBeVisible();
  const { items } = await ws.call("terminal.list", {});
  expect(items).toHaveLength(1);
  expect(items[0]?.project_id).toBe(project.id);

  // A file that can't be copied: going on without the command would not help.
  await ws.call("repository.set_setup", {
    id: made.repository,
    setup_command: "",
    copy_files: [".env"],
  });
  await rm(join(made.checkout, ".env"));
  const other = await make(ws, made, "Pricing", "setup_failed");
  await ws.open("projects", "project", other.id, "page");
  await expect(panel(page).getByRole("alert")).toContainText(
    "File 1 of the list, .env: There is no such file in your checkout.",
  );
  await expect(button(page, "Run setup again")).toBeVisible();
  await expect(button(page, "Use it as it is")).toHaveCount(0);
});

test("workspace_findings_ui: a project leaves a channel whose name is gone", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { channel, project } = await ws.project([margo]);
  const { id: other } = await ws.call("channel.create", { name: "Platform" });
  const { page } = ws;
  const move = page.getByRole("region", { name: "Move this project" });
  await ws.open("projects", "project", project, "page");
  await expect(page.getByText("Folder, not isolated")).toBeVisible();
  await expect(move).toHaveCount(0);
  await ws.call("project.close", { id: project });
  await ws.call("channel.archive", { id: channel });
  await ws.call("channel.purge", { id: channel });
  await ws.call("project.reopen", { id: project });
  await expect(move).toContainText("deleted for good");
  expect(await violations(page)).toEqual([]);
  await move.getByRole("button", { name: "Move this project" }).click();
  await expect(move).toHaveCount(0);
  // The page shows it before the engine has it.
  await expect
    .poll(
      async () => (await ws.call("project.get", { id: project })).channel_id,
    )
    .toBe(other);
});

test("repositories: where they are changed, and how one leaves", async ({
  ws,
}) => {
  const made = await ready(ws, { setup_command: "echo ok" });
  await git(made.checkout, "branch", "develop");
  const project = await make(ws, made);
  const { page } = ws;
  await ws.open("settings", "workspaces");
  await expect(page.getByText(join(ws.goober.dir, "workspaces"))).toBeVisible();
  // The setup of a project is that of its repository.
  await ws.open("projects", "project", project.id, "settings");
  await expect(
    page.getByText(/Shared by every project from .*shop/),
  ).toBeVisible();
  await expect(command(page)).toHaveValue("echo ok");

  await ws.open("settings", "workspaces");
  await expect(page.getByText("Has a setup command")).toBeVisible();
  await page.getByRole("link", { name: /^Edit/ }).click();
  await page
    .getByLabel("New projects start from")
    .selectOption("refs/heads/develop");
  await expect
    .poll(async () => {
      const { repository } = await ws.call("repository.get", {
        id: made.repository,
      });
      return repository.default_base_ref;
    })
    .toEqual({ text: "refs/heads/develop" });
  await button(page, "Remove").click();
  await expect(dialog(page)).toContainText(
    "What stays: the repository on your Mac",
  );
  await dialog(page).getByRole("button", { name: "Remove" }).click();
  await expect(dialog(page).getByRole("alert")).toContainText(
    "An open project uses this repository",
  );
  await ws.call("project.close", { id: project.id });
  await dialog(page).getByRole("button", { name: "Remove" }).click();
  await expect(page.getByText("There are none yet.")).toBeVisible();
  expect(existsSync(join(made.checkout, "page.txt"))).toBe(true);

  // Where new ones go. The engine looks at the folder first.
  await ws.folderDialog(await ws.folder("with space"));
  await button(page, "Choose another").click();
  await expect(page.getByRole("alert")).toContainText("Not changed.");
  await ws.goober.call("settings.get");
  await page.getByLabel("Stop a setup after this many minutes").fill("5");
  await page.keyboard.press("Enter");
  await expect
    .poll(
      async () =>
        (await ws.call("settings.get", {}))["workspaces.setup_minutes"],
    )
    .toBe(5);
});
