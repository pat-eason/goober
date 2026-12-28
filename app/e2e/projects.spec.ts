// Ends of channels, agents of one project, and projects in a git worktree.

import { mkdir, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import { LIMITS } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { quietShell } from "./terminals.ts";
import {
  checkout,
  expect,
  expectReachable,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const heading = (page: Page) => page.locator(".page h1");
const tree = (page: Page) => page.locator('[data-tour-part="nav-tree"]');
const alert = (page: Page) => page.getByRole("alert");

async function agent(ws: Workspace, name: string): Promise<string> {
  const { agent } = await ws.call("agent.create", {
    handle: name.toLowerCase(),
    name,
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  return agent.id;
}

test("channel_purge: an archived channel loses its name, and its projects stay", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { channel, project } = await ws.project([margo]);
  await ws.call("channel.update", { id: channel, purpose: "Paid orders." });
  const { id: other } = await ws.call("channel.create", { name: "Platform" });
  await ws.call("session.create", { project_id: project, title: "Payment" });
  await ws.call("session.create", { project_id: project, title: "Taxes" });
  const { page } = ws;
  const dialog = page.locator("dialog");
  const erase = page.getByRole("button", { name: "Delete", exact: true });

  await ws.open("projects", "channel", channel);
  await expect(page.getByText("Delete its name")).toHaveCount(0);
  await page.getByRole("button", { name: "Archive" }).click();
  // As long as a project in it is open, it says so and has no button.
  await expect(
    page.getByText("is still open. Close it first, or move it"),
  ).toContainText("checkout");
  await expect(erase).toHaveCount(0);
  await ws.call("project.close", { id: project });
  await erase.click();
  await expect(dialog).toContainText("What goes: the channel's name");
  await expect(dialog).toContainText("What stays: the projects in it");
  await expect(dialog).toContainText("can't be undone");
  await expect(dialog).toContainText("Time Machine");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  expect(await violations(page)).toEqual([]);

  // Somebody else opens the project while it asks.
  await ws.call("project.reopen", { id: project });
  await dialog.getByRole("button", { name: "Delete it for good" }).click();
  await expect(dialog.getByRole("alert")).toHaveText(
    "A project in this channel is open. Close it, or move it to another channel, and try again.",
  );
  await ws.call("project.close", { id: project });
  await dialog.getByRole("button", { name: "Delete it for good" }).click();

  await expect(heading(page)).toHaveText("Deleted name");
  await expect(heading(page).locator(".purged")).toBeVisible();
  await expect(page.locator(".kept li")).toHaveText([
    "1 project with a name of its own",
    "0 messages",
    "2 titles of sessions and threads",
    "0 instructions to coding runs",
  ]);
  await expect(page.locator(".toast")).toHaveCount(0);
  const content = await page.content();
  expect(content).not.toContain("Growth");
  expect(content).not.toContain("Paid orders.");
  expect(await ws.call("channel.get", { id: channel })).toMatchObject({
    name: "purged",
    purpose: "purged",
    archived: true,
  });

  // There is no way back, and nothing that would be refused.
  await expect(page.getByRole("button", { name: "Bring back" })).toHaveCount(0);
  await expect(page.locator(".page").getByRole("textbox")).toHaveCount(0);
  await expect(page.locator(".page input")).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);
  await ws.open("projects");
  await expect(page.getByText("can't come back")).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: "Deleted" }).click();
  await page.getByRole("button", { name: "Show what was kept" }).click();
  await expect(page.locator(".kept li").first()).toContainText("1 project");

  // Its project goes on, and can leave.
  await page.getByRole("main").getByRole("link", { name: "checkout" }).click();
  await expect(heading(page)).toHaveText("checkout");
  await ws.open("projects", "project", project, "settings");
  await expect(page.getByText("The name of this channel was")).toBeVisible();
  await page.getByRole("button", { name: "Open again" }).click();
  await expect(tree(page)).not.toContainText("checkout");
  // Nobody can change who is in that channel any more, so nothing says so.
  await expect(page.getByText("comes from the channel.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Add agent" })).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Channel settings" }),
  ).toHaveCount(0);
  // A session can start in it all the same, and not in another project.
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.open("projects", "new-session", project);
  await expect(page.getByLabel("Project", { exact: true })).toHaveValue(
    project,
  );
  await ws.begin();
  await expect(page.locator(".session-who")).toContainText("Margo");
  await ws.open("projects", "project", project, "settings");
  await page.getByLabel("Channel", { exact: true }).selectOption(other);
  await expect(tree(page)).toContainText("checkout");
  await expect(
    page.getByLabel("Channel", { exact: true }).locator("option"),
  ).toHaveText(["⁨Platform⁩"]);
});

test("project_agents: some are only in this project, after those of the channel", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const [finch, wren, ivy] = [
    await agent(ws, "Finch"),
    await agent(ws, "Wren"),
    await agent(ws, "Ivy"),
  ];
  const { channel, project } = await ws.project([margo]);
  const { page } = ws;
  const own = page.locator("[data-own-agents] .about-name");
  const add = page.getByRole("button", { name: "Add agent" });
  const who = page.getByLabel("Who joins this project");
  const stored = async () =>
    (await ws.call("project.get", { id: project })).agents;

  await ws.open("projects", "project", project, "settings");
  await expect(page.getByText("comes from")).toContainText("Margo");
  for (const name of ["Wren", "Finch", "Ivy"]) {
    await add.click();
    await expect(who).toBeFocused();
    // Nobody who is there already.
    await expect(who).not.toContainText("Margo");
    await who.selectOption({ label: `⁨${name}⁩, @${name.toLowerCase()}` });
    await page.getByRole("button", { name: "Add", exact: true }).click();
    await expect(own.last()).toContainText(name);
    await expect(add).toBeFocused();
  }
  expect(await stored()).toEqual([wren, finch, ivy]);
  await expect(page.getByText("Only in this project")).toHaveCount(3);
  // The form has nobody left to offer, and says so.
  await add.click();
  await expect(page.getByText("Every agent takes part here")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
  expect(await violations(page)).toEqual([]);

  // Undo puts somebody back where they were.
  await page
    .getByRole("button", { name: "Remove Finch from this project" })
    .click();
  await expect(own).toHaveText([/^Wren/, /^Ivy/]);
  await expect(add).toBeFocused();
  await expect(page.locator(".toast")).toContainText("isn't in");
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(own).toHaveText([/^Wren/, /^Finch/, /^Ivy/]);
  expect(await stored()).toEqual([wren, finch, ivy]);

  // Somebody can be in both, and an archived one keeps the place.
  await ws.call("channel.set_agents", {
    id: channel,
    agents: [margo, finch],
    lead: margo,
  });
  await expect(page.getByText("and also in")).toBeVisible();
  await ws.call("agent.archive", { id: wren });
  await expect(page.getByText("Archived, so it joins nothing new")).toHaveCount(
    1,
  );

  // Those are who joins a session, unless the user chooses others.
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.open("projects", "new-session", project);
  await expect(
    page
      .getByRole("group", { name: "Who takes part" })
      .getByRole("button", { pressed: true }),
  ).toHaveText([/Margo/, /Finch/, /Ivy/]);
  await ws.begin();
  await expect(page.locator(".session-who li")).toHaveText([
    /Margo/,
    /Finch/,
    /Ivy/,
  ]);

  // A closed project shows them and changes nothing.
  await ws.call("project.close", { id: project });
  await ws.open("projects", "project", project, "settings");
  await expect(own).toHaveCount(3);
  await expect(add).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Remove/ })).toHaveCount(0);
  await ws.restart();
  expect(await stored()).toEqual([wren, finch, ivy]);
});

test("project_agents: no more than the engine takes, and it says so at the field", async ({
  ws,
}) => {
  await ws.onboard();
  const all: string[] = [];
  for (let i = 0; i <= LIMITS.agents; i++)
    all.push(await agent(ws, `Helper${i}`));
  const { project } = await ws.project([]);
  await ws.call("project.set_agents", {
    id: project,
    agents: all.slice(0, LIMITS.agents - 1),
  });
  const { page } = ws;
  await ws.open("projects", "project", project, "settings");
  const add = page.getByRole("button", { name: "Add agent" });
  await add.click();
  const who = page.getByLabel("Who joins this project");
  await expect(who).toBeVisible();
  // Another client takes the last place.
  await ws.call("project.set_agents", {
    id: project,
    agents: all.slice(0, LIMITS.agents),
  });
  const rows = page.locator("[data-own-agents] .row");
  await expect(rows).toHaveCount(LIMITS.agents);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(alert(page)).toHaveText(
    "Not added. That's more agents than can take part.",
  );
  await expect(who).toHaveAttribute("aria-invalid", "true");
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(rows).toHaveCount(LIMITS.agents);
  await expect(add).toHaveCount(0);
  await expect(page.getByText("16 agents of its own")).toBeVisible();
});

/** A repository that copies a file which git ignores, and runs nothing. */
async function repository(ws: Workspace): Promise<string> {
  const folder = await checkout(ws, "shop-repo");
  const { repository } = await ws.call("repository.add", { main_path: folder });
  await ws.call("repository.set_setup", {
    id: repository.id,
    copy_files: [".env"],
  });
  return repository.id;
}

test("a project leads to its terminals for as long as it is open", async ({
  ws,
}) => {
  await quietShell(ws.goober);
  const { project } = await ws.project();
  const { page } = ws;
  // They are tabs beside its session, and a session is where a project leads.
  await ws.open("projects", "project", project);
  await expect(page).toHaveURL(new RegExp(`/project/${project}/new$`));
  await page.getByRole("button", { name: "New tab" }).click();
  await page.getByRole("menuitem", { name: "Terminal", exact: true }).click();
  await expect(page.getByRole("tab", { name: "Terminal 1" })).toBeVisible();
  const terminals = async () =>
    (await ws.call("terminal.list", {})).items.map((each) => [
      each.project_id,
      each.state,
    ]);
  await expect.poll(terminals).toEqual([[project, "running"]]);
  await page.locator(".xterm-helper-textarea").focus();
  await page.keyboard.type("exit\n");
  await expect.poll(terminals).toEqual([[project, "exited"]]);
  await ws.call("project.close", { id: project });
  await ws.open("projects", "project", project);
  await expect(page.getByText("Closed. Nothing new can start")).toBeVisible();
  await expect(page.getByRole("button", { name: "New tab" })).toHaveCount(0);
});

test("worktree: a project in one can be used, whatever became of its folder", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { channel } = await ws.project([margo]);
  const id = await repository(ws);
  const create = (name: string) =>
    ws.call("project.create", {
      agent_reading: false,
      channel_id: channel,
      name,
      workspace: { kind: "worktree", repository_id: id, setup: "run" },
    });
  const state = async (id: string) =>
    (await ws.call("project.get", { id })).workspace.state;
  const { page } = ws;
  const line = page.locator("[data-workspace]");

  // Ready: nothing to say, apart from the branch.
  const fine = await create("pricing");
  await expect.poll(() => state(fine.id)).toBe("ready");
  await ws.open("projects", "project", fine.id, "page");
  await expect(page.locator(".fact-branch")).toHaveText("goober/pricing");
  await expect(page.getByText("not isolated")).toHaveCount(0);
  await expect(line).toHaveCount(0);

  // The folder is gone. The engine only finds out when it is asked.
  const { path } = fine.workspace;
  if (path === null || path === "purged") throw new Error("it has no path");
  await rename(path.text, `${path.text}-away`);
  await ws.open("projects", "project", fine.id, "settings");
  await expect(line).toContainText("isn't where it was");
  expect(await violations(page)).toEqual([]);
  await line.getByRole("link", { name: "See what you can do" }).click();
  await page.getByRole("button", { name: "Check again" }).click();
  await expect(alert(page)).toContainText("doesn't find the workspace there");
  // Sessions need no folder.
  await expect(line).toContainText("Sessions still work.");
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["I am."] }]);
  await page
    .getByRole("main")
    .getByRole("link", { name: "New session" })
    .click();
  const first = page.getByRole("textbox", {
    name: "Message for a new session",
  });
  await first.fill("Is anybody there?");
  await first.press("Enter");
  await expect(page.locator(".session-who")).toContainText("Margo");
  await expect(page.locator(".log")).toContainText("I am.");
  // It is back, and nobody has to load anything again.
  await ws.open("projects", "project", fine.id, "page");
  await expect(line).toBeVisible();
  await rename(`${path.text}-away`, path.text);
  await page.getByRole("button", { name: "Check again" }).click();
  await expect(line).toHaveCount(0);

  // The setup fails, because a file to copy is missing.
  await rm(join(ws.folders, "shop-repo", ".env"));
  const broken = await create("taxes");
  await expect.poll(() => state(broken.id)).toBe("setup_failed");
  await tree(page).getByRole("link", { name: "taxes", exact: true }).click();
  await expect(line).toContainText("didn't finish");
  await ws.open("projects", "project", broken.id, "settings");
  await expect(line).toContainText("didn't finish");

  // Closing and deleting work in this state as well.
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.locator("dialog")).toContainText("the name of its branch");
  await page.getByRole("button", { name: "Delete them for good" }).click();
  await expect(heading(page)).toHaveText("Deleted name");
  await expect(line).toHaveCount(0);
});

test("worktree: the folder of a project can be gone as well", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { project } = await ws.project([margo]);
  const { page } = ws;
  const line = page.locator("[data-workspace]");
  await rename(join(ws.folders, "shop"), join(ws.folders, "elsewhere"));
  await ws.open("projects", "project", project, "page");
  await expect(line).toContainText("This workspace's folder is gone");
  // What has no branch can't be made again, and nobody is told that it can.
  await expect(page.getByText("Rebuild")).toHaveCount(0);
  await expect(line).not.toContainText("everything you committed");
  await mkdir(join(ws.folders, "shop"));
  await page.getByRole("button", { name: "Check again" }).click();
  await expect(line).toHaveCount(0);
});
