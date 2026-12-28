// A new piece of work, from its name to a coding tool that runs in it. With real
// repositories, an engine of its own and stand-ins for the tools.

import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import type { CodingRun, Project, Session } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { drawerOf } from "./drawer.ts";
import { SlowGit } from "./slow-git.ts";
import { Installed } from "./stand-ins.ts";
import { Run, TOOL } from "./tools.ts";
import {
  checkout,
  expect,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const button = (page: Page, name: string | RegExp) =>
  page.getByRole("button", { name, exact: typeof name === "string" });
const line = (page: Page) => page.locator(".copy-line");
const panel = (page: Page) => page.locator(".workspace-panel");
const tabs = (page: Page) => page.locator(".tab-bar [role=tab]");
const message = (page: Page) => page.getByLabel("Message for a new session");
/** In a session that began with a tool, before anybody takes part. */
const question = (page: Page) => page.getByLabel("Message for your agents");
const trail = (page: Page) => page.locator(".trail");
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

const sessionsOf = async (ws: Workspace, project: string): Promise<Session[]> =>
  (await ws.call("session.list", {})).items.filter(
    ({ project_id }) => project_id === project,
  );

/** The one that a project begins with. */
async function sessionOf(ws: Workspace, project: string): Promise<Session> {
  await expect.poll(async () => (await sessionsOf(ws, project)).length).toBe(1);
  return (await sessionsOf(ws, project))[0] as Session;
}

const runs = async (ws: Workspace): Promise<CodingRun[]> =>
  (await ws.call("coding_run.list", {})).items;

/** The only one there is, once it takes orders. */
async function onlyRun(ws: Workspace): Promise<Run> {
  // For a moment it is there without its terminal.
  await expect
    .poll(async () => (await runs(ws)).map((run) => run.terminal_id !== null))
    .toEqual([true]);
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

/** What the browser does with Command and V, without the clipboard of this Mac. */
const pasteInto = (field: Locator, text: string): Promise<boolean> =>
  field.evaluate((field, text) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", text);
    const event = { clipboardData, bubbles: true, cancelable: true };
    return field.dispatchEvent(new ClipboardEvent("paste", event));
  }, text);

async function openForm(ws: Workspace, { channel }: Made): Promise<void> {
  await ws.open("projects", "new-project", channel);
  await expect(ws.page.getByLabel("Start from")).toHaveValue(/^refs\//);
}

test("name_from_a_ticket: a link that is pasted names the project and its branch", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { page } = ws;
  await openForm(ws, made);
  const field = projectName(page);
  const paste = (text: string) => pasteInto(field, text);
  const before = await field.inputValue();
  await field.focus();
  await field.press("Meta+a");
  const link =
    "https://linear.app/acme/issue/ABC-455/dedupe-webhook-deliveries";
  expect(await paste(link)).toBe(false);
  await expect(field).toHaveValue("ABC-455 Dedupe webhook deliveries");
  await expect(branchField(page)).toHaveValue(
    "goober/abc-455-dedupe-webhook-deliveries",
  );
  await field.press("Meta+z");
  await expect(field).toHaveValue(before);
  // It is pasted as it is where it isn't all of the name, or no ticket.
  await field.press("End");
  expect(await paste(link)).toBe(true);
  await field.press("Meta+a");
  expect(await paste("https://example.com/")).toBe(true);
});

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
  const session = await sessionOf(ws, project.id);
  await expect.poll(() => hash(page)).toBe(`#/projects/session/${session.id}`);
  await expect(line(page)).toContainText("Making the copy.");
  await expect(line(page)).toContainText(`${TOOL} starts when it's done.`);
  // It is called like the project, and that is said once.
  expect(session.title).toEqual({ text: "ABC-123 Gift cards" });
  await expect(page.locator("main h1")).toHaveText("ABC-123 Gift cards");
  await expect(trail(page)).toHaveText("ABC-123 Gift cards");
  await slow.begun();
  expect(await runs(ws)).toEqual([]);
  expect(await violations(page)).toEqual([]);
  // What is written meanwhile stays, and nothing takes the keyboard from it.
  await question(page).fill("Half a thought");
  // The page about the copy is one click away, and so is the way back.
  await line(page).getByRole("link", { name: "Details" }).click();
  await expect(panel(page)).toContainText("Setting up the workspace");
  await page.goBack();
  await expect(question(page)).toHaveValue("Half a thought");

  await slow.works();
  const run = await onlyRun(ws);
  await expect(line(page)).toHaveCount(0);
  await expect(tabs(page)).toHaveCount(2);
  await expect(question(page)).toHaveValue("Half a thought");
  expect((await runs(ws))[0]?.session_id).toBe(session.id);
  const { argv, cwd } = await callOf(ws, run);
  expect(cwd).toBe(pathOf(project));
  // An option for its hooks and the id of its conversation. No text.
  expect(argv).toHaveLength(4);
  expect(argv.join(" ")).not.toContain("Gift");
  expect(await git(cwd, "branch", "--show-current")).toBe(
    "goober/abc-123-gift-cards",
  );
  // Nobody has joined by themselves, and nobody was asked anything.
  expect((await sessionOf(ws, project.id)).agents).toEqual([]);
  expect(await ws.requests()).toEqual([]);

  // The next one from here begins the same way.
  await openForm(ws, made);
  await expect(page.getByRole("radio", { name: TOOL })).toBeChecked();
});

test("create_lands_in_work_area: what a tool changes, and the agents to ask about it, are in one place", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { page } = ws;
  await openForm(ws, made);
  await page.getByRole("radio", { name: TOOL }).check();
  await projectName(page).fill("Gift cards");
  await projectName(page).press("Enter");
  const run = await onlyRun(ws);
  const project = await projectCalled(ws, "Gift cards");
  const { id } = await sessionOf(ws, project.id);
  await expect(tabs(page).nth(1)).toHaveAttribute("aria-selected", "true");
  const { cwd } = await callOf(ws, run);
  await writeFile(join(cwd, "gift.txt"), "Ten dollars\n");
  await page.keyboard.press("Meta+Alt+b");
  await expect(drawerOf(page)).toContainText("gift.txt");

  // The tab in use is behind the one name that both have.
  await expect(trail(page)).toHaveText(`Gift cards/${TOOL}`);
  await tabs(page).first().click();
  await expect(trail(page)).toHaveText("Gift cards");
  await expect(page.locator(".session")).toContainText(
    "Ask your agents about this work",
  );
  await expect(page.locator(".session")).toContainText(
    "joins and answers when you send something.",
  );
  expect(await violations(page)).toEqual([]);

  // They join with the first message and not before.
  await question(page).fill("Is the amount right?");
  expect((await sessionOf(ws, project.id)).agents).toEqual([]);
  await ws.script([{ text: ["Ten is what you wanted."] }]);
  await question(page).press("Enter");
  await expect(page.locator(".session")).toContainText(
    "Ten is what you wanted.",
  );
  await ws.quiet(id);
  expect((await sessionOf(ws, project.id)).agents).toHaveLength(1);
  const next = page.locator(".session .composer textarea");
  await expect(next).toHaveValue("");
  await expect(next).toBeFocused();
  expect(await ws.requests()).toHaveLength(1);
});

test("new_session_tools: a session begins with a tool or a terminal, once and with its own name", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { page } = ws;
  await openForm(ws, made);
  await page.getByRole("radio", { name: "Your agents" }).check();
  await projectName(page).fill("Gift cards");
  await projectName(page).press("Enter");
  const { id } = await projectCalled(ws, "Gift cards");
  await expect.poll(() => stateOf(ws, id)).toBe("ready");
  const start = page.getByRole("group", { name: "Start with" });
  await message(page).fill("Half a thought");

  // The first one is the project itself. Two clicks are one session.
  await button(page, TOOL).dblclick();
  await onlyRun(ws);
  const [first, ...more] = await sessionsOf(ws, id);
  expect(more).toEqual([]);
  expect(first).toMatchObject({ title: { text: "Gift cards" }, agents: [] });
  await expect
    .poll(() => hash(page))
    .toContain(`#/projects/session/${first?.id}/run/`);
  await tabs(page).first().click();
  await expect(question(page)).toHaveValue("Half a thought");

  // Those after it are called what they began with.
  for (const name of ["Terminal", "Terminal 2"]) {
    await ws.open("projects", "project", id, "new");
    await expect(start).toBeVisible();
    await start.getByRole("button", { name: "Terminal" }).click();
    await expect(page.locator("main h1")).toHaveText(name);
    await expect(trail(page)).toHaveText(/^Gift cards\/Terminal( 2)?\/./);
  }
  expect(await sessionsOf(ws, id)).toHaveLength(3);
  expect(await ws.requests()).toEqual([]);
  // Going back leads through its tabs to what was before, and not to another new
  // session.
  await page.goBack();
  await expect(tabs(page).first()).toHaveAttribute("aria-selected", "true");
  await page.goBack();
  await expect(page.locator("main h1")).toHaveText("Terminal");
});

test("branch_name: it follows the project, takes the team's own, and says what git would", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { page } = ws;
  const alert = page.locator("main").getByRole("alert");
  await openForm(ws, made);
  await page.getByRole("radio", { name: "Your agents" }).check();
  await projectName(page).fill("ABC-123 Gift cards");
  await expect(branchField(page)).toHaveValue("goober/abc-123-gift-cards");

  // Each of these is a sentence at the field, and nothing is made with it.
  for (const [name, says] of [
    ["-feature", "A branch can't start with a dash."],
    ["feature/gift cards", "A branch can't have spaces."],
    ["feature/abc..123", "A branch can't have two dots in a row."],
    ["feature/abc-123.lock", "Git keeps names that end with .lock"],
    ["feature/abc\u{200b}123", "a character in this name that nobody can see"],
    ["main", "There is a branch main already."],
    ["main/gift", "There is a branch called main"],
  ] as const) {
    await branchField(page).fill(name);
    await expect(alert).toHaveCount(1);
    await expect(alert).toContainText(says);
    await branchField(page).press("Enter");
    await expect(branchField(page)).toBeFocused();
    await expect(alert).toHaveCount(1);
  }
  expect(await violations(page)).toEqual([]);
  expect(await projects(ws)).toEqual([]);
  expect(await git(made.main, "branch", "--format=%(refname:short)")).toBe(
    "main",
  );

  // What was typed stays when the project gets another name.
  await branchField(page).fill("feature/abc-123");
  await expect(alert).toHaveCount(0);
  await projectName(page).fill("Gift cards");
  await expect(branchField(page)).toHaveValue("feature/abc-123");
  await projectName(page).press("Enter");
  const { id } = await projectCalled(ws, "Gift cards");
  await expect.poll(() => stateOf(ws, id)).toBe("ready");
  const project = await ws.call("project.get", { id });
  expect(await git(pathOf(project), "branch", "--show-current")).toBe(
    "feature/abc-123",
  );

  // The next one begins like it. A name that is taken is said once, with the way
  // to what has it.
  await openForm(ws, made);
  await projectName(page).fill("Taxes");
  await expect(branchField(page)).toHaveValue("feature/taxes");
  await projectName(page).fill("gift CARDS");
  await expect(alert).toContainText("already has a project with this name.");
  await projectName(page).press("Enter");
  await expect(alert).toHaveCount(1);
  await projectName(page).fill("Taxes");
  await branchField(page).fill("feature/abc-123");
  await expect(alert).toHaveCount(1);
  const way = page.getByRole("link", { name: /^Go to .Gift cards/ });
  await expect(way).toHaveAttribute("href", `#/projects/project/${id}`);
  await projectName(page).fill("x".repeat(211));
  await expect(alert.first()).toHaveText(
    "A name can have 100 characters, and this one has 211.",
  );

  // The button is in sight in the smallest window, and nothing with the keyboard
  // is behind it.
  await toSize(ws, 860, 600);
  const create = button(page, "Create project");
  await expect(create).toBeInViewport({ ratio: 1 });
  const setup = page.locator("details.setup-box summary");
  await setup.focus();
  const [over, under] = [await setup.boundingBox(), await create.boundingBox()];
  expect((over?.y ?? 0) + (over?.height ?? 0)).toBeLessThan(under?.y ?? 0);
});

test("existing_branch: one that is there opens as it is, and one that is in use says where", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { main } = made;
  const { page } = ws;
  // Pushed by somebody else, and fetched here.
  const shared = await checkout(ws, "shared");
  await git(shared, "branch", "feature/later");
  await git(main, "remote", "add", "origin", shared);
  await git(main, "fetch", "-q", "origin");
  await git(main, "branch", "release");
  const elsewhere = join(ws.folders, "hotfix");
  await git(main, "worktree", "add", "-q", "-b", "hotfix", elsewhere);
  const before = await git(main, "branch", "--format=%(refname:short)");
  const alert = page.locator("main").getByRole("alert");
  const existing = async () => {
    await openForm(ws, made);
    await page.getByRole("radio", { name: "Your agents" }).check();
    await page.getByRole("radio", { name: "Existing branch" }).check();
  };
  const branchOf = async (name: string) => {
    const { id } = await projectCalled(ws, name);
    await expect.poll(() => stateOf(ws, id)).toBe("ready");
    const folder = pathOf(await ws.call("project.get", { id }));
    return git(folder, "branch", "--show-current");
  };

  await existing();
  await branchField(page).fill("hotfix");
  await expect(alert).toContainText("hotfix is checked out in");
  await expect(alert).toContainText("/hotfix. Switch to another branch");
  await branchField(page).press("Enter");
  await branchField(page).fill("nowhere");
  await expect(alert).toContainText("There is no branch nowhere here.");
  await branchField(page).press("Enter");
  await expect(branchField(page)).toBeFocused();
  expect(await violations(page)).toEqual([]);
  expect(await projects(ws)).toEqual([]);

  // The project is called what the branch is about.
  await branchField(page).fill("release");
  await expect(projectName(page)).toHaveValue("release");
  await branchField(page).press("Enter");
  expect(await branchOf("release")).toBe("release");
  expect(await git(main, "branch", "--format=%(refname:short)")).toBe(before);

  await existing();
  await branchField(page).fill("release");
  await expect(alert).toContainText(
    /^The project .release. has release already/,
  );
  await expect(
    page.getByRole("link", { name: /^Go to .release/ }),
  ).toBeVisible();
  await branchField(page).fill("feature/later");
  await expect(page.locator(".branch-part")).toContainText(
    "Makes feature/later here, and it follows origin/feature/later.",
  );
  await expect(projectName(page)).toHaveValue("later");
  await branchField(page).press("Enter");
  expect(await branchOf("later")).toBe("feature/later");
  expect(
    await git(main, "rev-parse", "--abbrev-ref", "feature/later@{upstream}"),
  ).toBe("origin/feature/later");
});

/**
 * What `ssh` would run on the server, on this Mac. The user's own git settings name
 * it, and it waits for the file `go`.
 */
async function serve(ws: Workspace, main: string, server: string) {
  const home = join(ws.goober.dir, "home");
  const ssh = join(home, "server/ssh");
  const go = join(home, "server/go");
  await mkdir(join(home, "server"), { recursive: true });
  await writeFile(
    ssh,
    `#!/bin/sh\n[ $# = 0 ] && exit\nwhile [ ! -e "${go}" ]; do sleep 0.05; done\nexec git-upload-pack '${server}'\n`,
    { mode: 0o755 },
  );
  // macOS looks at a new program before it starts for the first time.
  await promisify(execFile)(ssh);
  await writeFile(join(home, ".gitconfig"), `[core]\n\tsshCommand = ${ssh}\n`);
  const address = "git@code.invalid:acme/billing.git";
  await git(main, "remote", "add", "origin", address);
  return { go: () => writeFile(go, "") };
}

test("fetch_new_branch: what somebody pushed a moment ago is one click away", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { main } = made;
  const { page } = ws;
  await openForm(ws, made);
  const line = page.locator(".fetch");
  const fetch = button(page, /^Fetch/);
  const alert = page.locator("main").getByRole("alert");
  // Nobody to ask.
  await expect(fetch).toHaveCount(0);

  const server = await checkout(ws, "shared");
  await git(server, "branch", "feature/later");
  const remote = await serve(ws, main, server);
  await ws.open("home");
  await openForm(ws, made);
  await expect(line).toContainText("Fetch to see what others have pushed.");
  await page.getByRole("radio", { name: "Your agents" }).check();
  await page.getByRole("radio", { name: "Existing branch" }).check();
  await branchField(page).fill("feature/later");
  await branchField(page).press("Enter");
  await expect(alert).toContainText(
    /There is no branch \W*feature\/later\W* here\. If somebody pushed it, fetch first\./,
  );

  // Where it goes is said before.
  await expect(fetch).toHaveText(/^Fetch from \W*code\.invalid\W*$/);
  await fetch.click();
  await expect(line).toContainText("Fetching. It can take a while.");
  expect(await violations(page)).toEqual([]);
  await remote.go();
  await expect(line).toContainText("Last fetched just now.");
  await expect(alert).toHaveCount(0);
  await expect(page.locator(".branch-part")).toContainText(
    /Makes \W*feature\/later\W* here/,
  );
  await branchField(page).press("Enter");
  const { id } = await projectCalled(ws, "later");
  await expect.poll(() => stateOf(ws, id)).toBe("ready");

  // What stands in the settings of the repository starts nothing.
  await git(main, "config", "core.sshCommand", "touch /tmp/never");
  await openForm(ws, made);
  await fetch.click();
  await expect(alert).toContainText("run git fetch in a terminal");
  await expect(line).toContainText(/Last fetched (just now|\d+ min ago)\./);
  expect(await violations(page)).toEqual([]);
});

test("pull_request_by_link: the work of a colleague is a pasted link and two clicks away", async ({
  ws,
}) => {
  const made = await ready(ws);
  const { page } = ws;
  const server = await checkout(ws, "server");
  const main = await ws.folder("billing");
  await git(main, "clone", "-q", server, ".");
  await git(main, "remote", "remove", "origin");
  await git(server, "checkout", "-q", "-b", "feature/totals");
  await writeFile(join(server, "page.txt"), "two\n");
  await writeFile(join(server, "total.txt"), "new\n");
  await git(server, "add", "page.txt", "total.txt");
  await git(server, "commit", "-q", "-m", "Add totals");
  await git(server, "update-ref", "refs/pull/31/head", "HEAD");
  const added = await ws.call("repository.add", { main_path: main });
  const remote = await serve(ws, main, server);
  const create = button(page, "Create project");
  const link = "https://code.invalid/acme/billing/pull/31/files#diff-1";

  // Another repository is chosen, and nobody has to look for the right one.
  await openForm(ws, made);
  const repository = page.getByLabel("Repository", { exact: true });
  await expect(repository).toHaveValue(made.repository);
  await projectName(page).press("Meta+a");
  await pasteInto(projectName(page), link);
  await expect(projectName(page)).toHaveValue("billing #31");
  await expect(repository).toHaveValue(added.repository.id);
  await expect(branchField(page)).toHaveValue(link);
  await expect(page.locator(".branch-part")).toContainText(
    '"Create project" gets the branch of acme/billing #31 from code.invalid.',
  );
  expect(await violations(page)).toEqual([]);
  await page.getByRole("radio", { name: "Your agents" }).check();
  await expect(button(page, /^Fetch/)).toHaveCount(0);
  await create.click();
  await expect(page.locator(".made")).toContainText(
    "Goober is getting the branch of acme/billing #31.",
  );
  expect(await violations(page)).toEqual([]);
  await remote.go();
  const project = await projectCalled(ws, "billing #31");
  await expect.poll(() => stateOf(ws, project.id)).toBe("ready");
  expect((await git(pathOf(project), "branch", "--show-current")).trim()).toBe(
    "feature/totals",
  );

  // What is in it can be read before anything starts, and nothing has.
  await expect(page).toHaveURL(new RegExp(`/project/${project.id}/new$`));
  await button(page, "2 changed files").click();
  await expect(drawerOf(page)).toContainText("total.txt");
  await expect(drawerOf(page)).toContainText("page.txt");
  const session = await sessionOf(ws, project.id);
  expect(await hash(page)).toBe(`#/projects/session/${session.id}`);
  expect(session.agents).toEqual([]);
  expect(await runs(ws)).toEqual([]);
  // It has its pull request, and nobody is asked to open another one.
  await expect(
    drawerOf(page).getByRole("button", { name: "Commit and push" }),
  ).toBeVisible();
  expect(await violations(page)).toEqual([]);

  // It is there now, and both fields say so.
  await openForm(ws, made);
  await projectName(page).press("Meta+a");
  await pasteInto(projectName(page), link);
  const alert = page.locator("main").getByRole("alert");
  await expect(alert).toContainText("already has a project with this name");
  await projectName(page).fill("Once more");
  await create.click();
  await expect(alert).toContainText(
    /The project \W*billing #31\W* has \W*feature\/totals\W* already\./,
  );
  await expect(branchField(page)).toHaveValue("origin/feature/totals");
  await page.getByRole("link", { name: /^Go to \W*billing #31/ }).click();
  await expect(page).toHaveURL(new RegExp(session.id));

  await openForm(ws, made);
  await projectName(page).press("Meta+a");
  await pasteInto(projectName(page), "https://code.invalid/acme/else/pull/8");
  await expect(page.locator("main")).toContainText(
    "None of your repositories here is acme/else.",
  );
  await expect(repository).toHaveValue(made.repository);
  expect(await violations(page)).toEqual([]);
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
  await question(page).fill("Where do we start?");
  await button(page, "Send").click();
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
  await expect(said).not.toContainText("hint:");
  await expect(button(page, "Try again")).toBeInViewport({ ratio: 1 });
  await expect(said).not.toContainText(ws.goober.dir);
  await expect(panel(page)).toContainText("on the branch goober/gift-cards");
  // The name was not the reason, so nobody is asked for another one.
  await expect(panel(page).getByRole("textbox")).toHaveCount(0);
  await expect(panel(page)).toContainText(`${TOOL} starts when it's done.`);
  expect(await violations(page)).toEqual([]);

  // Beside all the other work it isn't called missing either.
  await ws.open("projects");
  const among = page.locator(".work-line", { hasText: "Gift cards" });
  await expect(among).toContainText("Folder not made");
  await page.goBack();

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
  const { id, workspace } = await projectCalled(ws, "Gift cards");
  await slow.begun();
  // Its session is there already, and has nothing in it that anybody would miss.
  await sessionOf(ws, id);
  await question(page).fill("Half a thought");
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
  expect(await sessionsOf(ws, id)).toEqual([]);
  expect(await slow.branches()).toEqual(["main", "release"]);
  expect(existsSync((workspace.path as { text: string }).text)).toBe(false);
  expect((await ws.call("terminal.list", {})).items).toEqual([]);

  await slow.works();
  await button(page, "Create project").click();
  const again = await projectCalled(ws, "Gift cards");
  await expect.poll(() => stateOf(ws, again.id)).toBe("ready");
  await expect(tabs(page)).toHaveCount(2);
  await tabs(page).first().click();
  await expect(question(page)).toHaveValue("Half a thought");
});
