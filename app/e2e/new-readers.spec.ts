// Agents that bring another company into a project whose files agents may read. The
// user's yes covers them, so the app says who can read what, wherever that happens.
// The engine is the real one, and openai.ts stands in for OpenAI.

import type { Locator, Page } from "@playwright/test";
import { OpenAi } from "./openai.ts";
import { Installed } from "./stand-ins.ts";
import { toastOn } from "./waiting.ts";
import {
  test as base,
  expect,
  expectReachable,
  violations,
  type Workspace,
} from "./workspace.ts";

const test = base.extend<{ openai: OpenAi }>({
  openai: async ({ ws }, use) => {
    await new Installed(ws).shell("");
    const openai = await OpenAi.start();
    await openai.standsIn(ws);
    await use(openai);
    openai.stop();
  },
});

/** A name that somebody wrote stands apart from the sentence around it. */
const marked = (name: string) => `\u2068${name}\u2069`;
const SOL = marked("Sol");
const ROOK = marked("Rook");
const MARGO = marked("Margo");
const POND = marked("Pond");
const TRAINING =
  "With a ChatGPT plan, OpenAI's settings for your ChatGPT account apply. Unless you opted out there, OpenAI may train on what your agents read, unlike with an API key.";
const SOL_READS_POND = `${SOL} can also read the files of ${POND}. What it reads goes to OpenAI.`;
const ROOK_READS_POND = `${ROOK} can also read the files of ${POND}. What it reads goes to OpenAI.`;

const main = (page: Page) => page.getByRole("main");
const field = (page: Page) =>
  page.locator(".session-body > .talk").locator("textarea");
const bar = (page: Page, kind: string) => page.locator(`[data-bar="${kind}"]`);
const notice = (page: Page) => page.locator(".goes-to-plan");
const add = (at: Locator) =>
  at.getByRole("button", { name: "Add", exact: true });
const undo = (page: Page) =>
  toastOn(page).getByRole("button", { name: "Undo" });
const optOut = (at: Locator) =>
  at.getByRole("link", { name: "How to opt out" });

const make = async (ws: Workspace, name: string, provider: string) =>
  (
    await ws.call("agent.create", {
      handle: name.toLowerCase(),
      name,
      provider,
      model: provider === "chatgpt" ? "gpt-sol" : "gpt-5.5",
    })
  ).agent.id;

/**
 * Margo answers with a key for Anthropic in Pond, whose files agents may read. Sol is
 * on the ChatGPT plan and Rook has a key for OpenAI, and both are nowhere.
 */
async function pond(ws: Workspace, openai: OpenAi) {
  const { margo } = await ws.onboard();
  for (const provider of ["anthropic", "openai"])
    await ws.call("secrets.set", { provider, key: "x" });
  await openai.signIn(ws);
  const sol = await make(ws, "Sol", "chatgpt");
  const rook = await make(ws, "Rook", "openai");
  const names = { channel: "Growth", project: "Pond" };
  const { channel, project } = await ws.project([margo], names, "on");
  return { margo, sol, rook, channel, project };
}

/** A session in which something was said. */
async function begun(ws: Workspace, project_id: string): Promise<string> {
  const { id } = await ws.call("session.create", { project_id, title: "Tax" });
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", { session_id: id, text: "Hm?" });
  await ws.quiet(id);
  return id;
}

async function another(
  ws: Workspace,
  channel_id: string,
  name: string,
  agent_reading = true,
): Promise<string> {
  const path = await ws.folder(name.toLowerCase());
  const workspace = { kind: "folder", path } as const;
  const params = { channel_id, name, workspace, agent_reading };
  return (await ws.call("project.create", params)).id;
}

const membersOf = async (ws: Workspace, id: string) =>
  (await ws.call("channel.get", { id })).agents;

test("joining a session: who can read the files too is said before the click, and after it", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { project } = await pond(ws, openai);
  const session = await begun(ws, project);
  await ws.open("projects", "session", session);
  const open = page.getByRole("button", { name: "Add agent" });
  const form = page.getByRole("form", {
    name: "Add an agent to this session",
  });
  const who = form.getByLabel("Who joins");
  await open.click();
  // With a key as well, and then there is nothing about training.
  await who.selectOption({ label: `${ROOK}, @rook` });
  await expect(notice(page)).toHaveText(ROOK_READS_POND);
  await who.selectOption({ label: `${SOL}, @sol` });
  await expect(notice(page)).toHaveText(
    `${SOL_READS_POND} ${TRAINING} How to opt out`,
  );
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);
  await form.getByRole("button", { name: "Cancel" }).click();

  // Somebody who is only mentioned.
  await field(page).fill("@sol And you?");
  await expect(bar(page, "outside")).toContainText(
    `Once added, ${SOL} reads everything said here so far. ${SOL_READS_POND} ${TRAINING}`,
  );
  await field(page).fill("@rook And you?");
  await expect(notice(page)).toHaveText(
    `Once added, ${ROOK} reads everything said here so far. ${ROOK_READS_POND}`,
  );
  await field(page).fill("");

  await open.click();
  await who.selectOption({ label: `${SOL}, @sol` });
  await add(form).click();
  await expect(bar(page, "joined")).toContainText(
    `${SOL_READS_POND} ${TRAINING}`,
  );
  await expect(optOut(bar(page, "joined"))).toBeVisible();
  expect(await violations(page)).toEqual([]);
  // Once more right before the first question to it.
  await field(page).fill("@sol And you?");
  await expect(bar(page, "provider")).toContainText(
    `${SOL_READS_POND} ${TRAINING}`,
  );
  await expect(optOut(bar(page, "provider"))).toBeVisible();
  await field(page).fill("");
  // OpenAI has access by now, so a key for it brings nobody new.
  await field(page).fill("@rook And you?");
  await expect(bar(page, "outside")).toContainText(ROOK);
  await expect(notice(page)).toHaveCount(0);
  await field(page).fill("");
  expect(openai.asked).toEqual([]);
});

test("joining a project: below the choice, in the form for a new agent, and in its settings after that", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { project, channel } = await pond(ws, openai);
  const settings = ["projects", "project", project, "settings"];
  await ws.open(...settings);
  const readers = page.locator(".reading-who");
  await expect(readers).toHaveText(`Agents here now: ${MARGO} (Anthropic).`);
  await page.getByRole("button", { name: "Add agent" }).click();
  const who = page.getByLabel("Who joins this project");
  await who.selectOption({ label: `${ROOK}, @rook` });
  await expect(notice(page)).toHaveText(ROOK_READS_POND);
  await who.selectOption({ label: `${SOL}, @sol` });
  await expect(notice(page)).toHaveText(
    `${SOL_READS_POND} ${TRAINING} How to opt out`,
  );
  expect(await violations(page)).toEqual([]);
  await add(main(page)).click();
  await expect(who).toHaveCount(0);
  // What stays, by name and with the company.
  await expect(readers).toHaveText(
    `Agents here now: ${MARGO} (Anthropic) and ${SOL} (OpenAI).`,
  );
  await expect(page.locator(".may-train")).toContainText(TRAINING);

  // Somebody who is made for a place that has such a project.
  const { id: ops } = await ws.call("channel.create", { name: "Ops" });
  await another(ws, ops, "Harbor");
  await ws.open("agents", "new", "projects", "channel", ops);
  await page
    .locator('.model-group[data-provider="chatgpt"]')
    .getByRole("radio")
    .first()
    .check();
  const name = page.getByRole("textbox", { name: "Name" });
  await name.fill("Pike");
  await expect(notice(page)).toContainText(
    `${marked("Pike")} can also read the files of ${marked("Harbor")}. What it reads goes to OpenAI. ${TRAINING}`,
  );
  // Where OpenAI is by now, and where nobody has said yes.
  await ws.open("agents", "new", "projects", "channel", channel);
  await expect(name).toHaveValue("Pike");
  await expect(notice(page)).toHaveCount(0);
});

test("another provider: which projects that is about is said before it is saved", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { margo, channel, project } = await pond(ws, openai);
  await another(ws, channel, "Harbor", false);
  await ws.open("agents", margo, "model");
  const rows = (provider: string) =>
    page
      .locator(`.model-group[data-provider="${provider}"]`)
      .getByRole("radio");
  await rows("openai").first().check();
  await expect(notice(page)).toHaveText(
    `${MARGO} can also read the files of ${POND}. What it reads goes to OpenAI.`,
  );
  await begun(ws, project);
  await rows("chatgpt").first().check();
  await expect(notice(page)).toHaveText(
    `${MARGO} takes part in sessions that have begun. Everything said there so far goes to OpenAI once ${MARGO} is asked. ${MARGO} can also read the files of ${POND}. What it reads goes to OpenAI. ${TRAINING} How to opt out`,
  );
  expect(await violations(page)).toEqual([]);
  // The one that it has.
  await rows("anthropic").first().check();
  await expect(notice(page)).toHaveCount(0);
});

test("a switch for a channel: said right after the click, with a way back", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { margo, sol, rook, channel } = await pond(ws, openai);
  await another(ws, channel, "Attic", false);
  await ws.open("projects", "channel", channel);
  const member = (name: string) => page.getByRole("checkbox", { name });
  await member("Rook").check();
  await expect(toastOn(page)).toContainText(ROOK_READS_POND);
  await expect(toastOn(page)).not.toContainText("train");
  expect(await membersOf(ws, channel)).toEqual([margo, rook]);
  await undo(page).click();
  await expect(member("Rook")).not.toBeChecked();
  expect(await membersOf(ws, channel)).toEqual([margo]);

  // The same from the page of the agent, and no more names than somebody reads.
  for (const name of ["Harbor", "Mill", "Yard"])
    await another(ws, channel, name);
  await ws.open("agents", sol);
  await member("Growth").check();
  await expect(toastOn(page)).toContainText(
    `${SOL} can also read the files of ${POND}, ${marked("Harbor")}, and 2 more. What it reads goes to OpenAI. ${TRAINING}`,
  );
  await expect(optOut(toastOn(page))).toBeVisible();
  expect(await violations(page)).toEqual([]);
  await toastOn(page)
    .getByRole("button", { name: "Close this message" })
    .click();
  // OpenAI has access by now.
  await ws.open("agents", rook);
  await member("Growth").check();
  await expect.poll(() => membersOf(ws, channel)).toEqual([margo, sol, rook]);
  await expect(toastOn(page)).toHaveCount(0);
});

test("moving a project: who is in the other channel can read it, and what can be undone", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { sol, rook, margo, channel, project } = await pond(ws, openai);
  const { id: ops } = await ws.call("channel.create", {
    name: "Ops",
    agents: [margo, sol, rook],
  });
  const at = async () =>
    (await ws.call("project.get", { id: project })).channel_id;
  await ws.open("projects", "project", project, "settings");
  const choice = page.getByLabel("Channel", { exact: true });
  await choice.selectOption(ops);
  // Whoever has the company that was there is not in it.
  const both = `${SOL} and ${ROOK} can also read the files of ${POND}. What they read goes to OpenAI. ${TRAINING}`;
  await expect(toastOn(page)).toContainText(both);
  await expect(toastOn(page)).not.toContainText(MARGO);
  expect(await at()).toBe(ops);
  await undo(page).click();
  await expect.poll(at).toBe(channel);
  await expect(choice).toHaveValue(channel);

  // Nothing can go back to a channel without a name.
  await ws.call("project.close", { id: project });
  await ws.call("channel.archive", { id: channel });
  await ws.call("channel.purge", { id: channel });
  await ws.call("project.reopen", { id: project });
  await ws.open("projects", "project", project, "page");
  await page
    .getByRole("region", { name: "Move this project" })
    .getByRole("button", { name: "Move this project" })
    .click();
  await expect(toastOn(page)).toContainText(both);
  expect(await violations(page)).toEqual([]);
  await expect(undo(page)).toHaveCount(0);
  await expect.poll(at).toBe(ops);
});
