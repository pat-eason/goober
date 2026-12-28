// Agents on a plan that look at the files of a project and write a plan document, from
// an app that has nothing yet. The engine is the real one. A script stands in for the
// coding tool, and openai.ts for OpenAI.

import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { type Asks, ClaudeTool, FILES, looks } from "./claude-tool.ts";
import { docsOn, documentsOf, openPlan } from "./documents.ts";
import { OpenAi } from "./openai.ts";
import { ON_MAX, Plans } from "./plans.ts";
import { Installed } from "./stand-ins.ts";
import {
  test as base,
  checkout,
  expect,
  git,
  violations,
  type Workspace,
} from "./workspace.ts";

const test = base.extend<{ openai: OpenAi }>({
  openai: async ({ ws }, use) => {
    const openai = await OpenAi.start();
    await openai.standsIn(ws);
    await use(openai);
    openai.stop();
  },
});

const main = (page: Page) => page.getByRole("main");
const heading = (page: Page) => page.locator("main h1");
const button = (page: Page, name: string | RegExp) =>
  main(page).getByRole("button", { name });
const place = (page: Page, id: string) => page.locator(`[data-place="${id}"]`);
const lines = (page: Page) => page.locator(".read-line");
const messages = (page: Page) => page.locator(".message");
const question = (page: Page) => page.locator('[data-bar="reading"]');
const reads = (page: Page) =>
  page.getByRole("checkbox", { name: "Let agents read this project's files" });
/** What OpenAI may do with what is read, wherever that is said. */
const training = (page: Page) => page.locator(".may-train");

const TRAINING =
  "With a ChatGPT plan, OpenAI's settings for your ChatGPT account apply. Unless you opted out there, OpenAI may train on what your agents read, unlike with an API key.";
const OPT_OUT =
  "https://help.openai.com/en/articles/7730893-data-controls-in-chatgpt";

const DOCUMENTS = [
  "list_documents",
  "read_document",
  "create_document",
  "edit_document",
];
const LOOK: Asks = {
  tool: "read_file",
  arguments: { path: "src/deliver.ts" },
};
const SEARCH: Asks = { tool: "search_files", arguments: { text: "waits" } };
const WRITE: Asks = {
  tool: "create_document",
  arguments: { title: "Longer waits", text: "Wait for two minutes.\n" },
};

/** A repository with a file that is worth a look. */
async function shop(ws: Workspace): Promise<string> {
  const folder = await checkout(ws, "shop");
  await ws.folder("shop/src");
  const file = "src/deliver.ts";
  await writeFile(join(folder, file), "export const waits = [60];\n");
  await git(folder, "add", file);
  await git(folder, "commit", "-q", "-m", "Deliver");
  return folder;
}

/**
 * From the limits to the first session. The question for its files is answered before
 * there is an agent, so where they go is said when the first one is made.
 */
async function setUp(
  ws: Workspace,
  ask: string,
  goesTo: string,
): Promise<string> {
  const { page } = ws;
  await expect(heading(page)).toHaveText("Limits");
  await button(page, "Use these limits").click();
  await expect(heading(page)).toHaveText("New project");
  await button(page, "Add a repository").click();
  // Nobody is there yet who would read, so no company is named.
  await expect(reads(page)).toBeChecked();
  await expect(main(page)).toContainText("is sent to each agent's provider.");
  await expect(training(page)).toHaveCount(0);
  await button(page, "Create project").click();
  await expect(heading(page)).toHaveText("New agent");
  await expect(page.locator(".goes-to-plan")).toHaveText(
    `\u2068Planner\u2069 can also read the files of \u2068shop\u2069. What it reads goes to ${goesTo}`,
  );
  await page.keyboard.press("Enter");
  await expect(page.locator(".home-card textarea")).toBeFocused();
  await page.keyboard.type(ask);
  await page.keyboard.press("Enter");
  return ws.begun();
}

/** Say something in the session that is open, and wait until all have answered. */
async function say(ws: Workspace, session: string, text: string) {
  await main(ws.page).locator("textarea").last().fill(text);
  await ws.page.keyboard.press("Enter");
  await expect(messages(ws.page).filter({ hasText: text })).toBeVisible();
  await expect(ws.page.locator("[data-unsent]")).toHaveCount(0);
  await ws.quiet(session);
}

/** Everybody may write plan documents. */
async function letWrite(ws: Workspace): Promise<void> {
  const { items } = await ws.call("agent.list", {});
  for (const { id } of items)
    await ws.call("agent.set_plan_documents", { id, on: true });
}

/** The only project there is. */
async function projectOf(ws: Workspace): Promise<string> {
  const { items } = await ws.call("project.list", {});
  expect(items).toHaveLength(1);
  return `${items[0]?.id}`;
}

/** The titles of the plan documents. */
async function documents(ws: Workspace): Promise<unknown[]> {
  const all = await documentsOf(ws, await projectOf(ws));
  return all.map(({ title }) => title !== "purged" && title.text);
}

async function openSettings(ws: Workspace): Promise<void> {
  await ws.open("projects", "project", await projectOf(ws), "settings");
  await expect(reads(ws.page)).toBeEnabled();
}

test("only_claude_plan: it reads the code and writes a document, and nobody speaks of OpenAI", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await ws.folderDialog(await shop(ws));
  await plans.tool.reply(looks(FILES, [SEARCH, LOOK], "For 60 seconds."));
  await ws.open("home", "models");
  await button(page, "Use it").click();
  const session = await setUp(
    ws,
    "How long do we wait?",
    "Anthropic. Anthropic's settings for your Claude account apply there.",
  );
  await expect(messages(page).last()).toContainText("For 60 seconds.");
  await expect(lines(page)).toHaveText("Read 1 file");
  await expect(main(page)).toContainText("Using your Claude plan.");
  await expect(main(page)).not.toContainText("can't read files");

  await letWrite(ws);
  const both = [...FILES, ...DOCUMENTS];
  await plans.tool.reply(looks(both, [LOOK, WRITE], "It is written down."));
  await say(ws, session, "Write down how to wait longer.");
  await expect(messages(page).last()).toContainText("It is written down.");
  await expect(lines(page)).toHaveText(["Read 1 file", "Read 1 file"]);
  expect(await documents(ws)).toEqual(["Longer waits"]);
  // Each answer of the model counts, and there is no other way to pay.
  await expect(page.locator("footer .today")).toHaveText(
    "Today6 of 300 requests",
  );
  expect(await ws.requests()).toEqual([]);

  await openSettings(ws);
  await expect(main(page)).toContainText(
    "What they read is sent to Anthropic.",
  );
  await expect(training(page)).toHaveCount(0);
  await ws.open("projects", "new-project");
  await expect(main(page)).toContainText(
    "What they read is sent to Anthropic.",
  );
  await expect(reads(page)).toBeEnabled();
  await expect(training(page)).toHaveCount(0);
});

test("only_chatgpt_plan: the same, and who gets the files says that OpenAI may train on them", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  await ws.folderDialog(await shop(ws));
  const saysYes = await openai.insteadOfBrowser(ws);
  await ws.open("home", "models");
  const chatgpt = place(page, "chatgpt");
  await chatgpt.getByRole("button", { name: "Continue with ChatGPT" }).click();
  await expect(chatgpt).toContainText(TRAINING);
  await chatgpt
    .getByRole("button", { name: "Continue in the browser" })
    .click();
  await saysYes();
  openai.replies.push(
    { asks: [SEARCH] },
    { asks: [LOOK] },
    { text: "For 60 seconds." },
  );
  const session = await setUp(
    ws,
    "How long do we wait?",
    `OpenAI. ${TRAINING} How to opt out`,
  );
  await expect(messages(page).last()).toContainText("For 60 seconds.");
  await expect(lines(page)).toHaveText("Read 1 file");
  await expect(main(page)).toContainText("Using your ChatGPT plan.");
  await expect(main(page)).not.toContainText("can't read files");
  expect(openai.asked.map(({ tools }) => tools)).toEqual([FILES, FILES, FILES]);
  expect(JSON.stringify(openai.asked.at(-1)?.input)).toContain("waits = [60]");

  await letWrite(ws);
  openai.replies.push(
    { asks: [LOOK] },
    { asks: [WRITE] },
    { text: "It is written down." },
  );
  await say(ws, session, "Write down how to wait longer.");
  await expect(messages(page).last()).toContainText("It is written down.");
  expect(await documents(ws)).toEqual(["Longer waits"]);

  // In the engine's own words, with the way to change that.
  await openSettings(ws);
  await expect(main(page)).toContainText("What they read is sent to OpenAI.");
  await expect(training(page)).toHaveText(`${TRAINING} How to opt out`);
  await expect(training(page).getByRole("link")).toHaveAttribute(
    "href",
    OPT_OUT,
  );
  await expect(reads(page)).toHaveAccessibleDescription(
    `${TRAINING} How to opt out`,
  );
  // The link is beside the switch, and not a part of it.
  await training(page).getByRole("link").focus();
  await expect(reads(page)).toBeChecked();
  expect(await violations(page)).toEqual([]);
  await ws.open("projects", "new-project");
  await expect(main(page)).toContainText("What they read is sent to OpenAI.");
  await expect(training(page)).toHaveText(`${TRAINING} How to opt out`);
  await expect(reads(page)).toBeEnabled();
  expect(await violations(page)).toEqual([]);
});

test("one_of_each: both are asked for at once, and each reads by itself", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  // Not with plans.ts, which answers for ChatGPT in the place of the engine.
  const tool = new ClaudeTool(ws.goober);
  await tool.is(ON_MAX);
  await ws.call("claude_plan.set_enabled", { enabled: true });
  await openai.signIn(ws);
  const make = async (name: string, provider: string, model: string) => {
    const handle = name.toLowerCase();
    const params = { handle, name, provider, model };
    return (await ws.call("agent.create", params)).agent.id;
  };
  const margo = await make("Margo", "claude_plan", "sonnet");
  const sol = await make("Sol", "chatgpt", "gpt-sol");
  await shop(ws);
  const { project } = await ws.project([margo, sol], {}, "not_told");
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Waits",
  });
  await ws.open("projects", "session", session);
  await expect(question(page)).toContainText(
    "What they read is sent to Anthropic and OpenAI.",
  );
  await expect(training(page)).toHaveText(`${TRAINING} How to opt out`);
  expect(await violations(page)).toEqual([]);
  await question(page).getByRole("button", { name: "Let them read" }).click();
  await expect(question(page)).toHaveCount(0);

  await letWrite(ws);
  const both = [...FILES, ...DOCUMENTS];
  await tool.reply(looks(both, [LOOK], "I see 60 seconds."));
  openai.replies.push(
    { asks: [LOOK] },
    { asks: [WRITE] },
    { text: "Then I wrote it down." },
  );
  await say(ws, session, "@margo @sol How long do we wait?");
  await expect(messages(page)).toContainText([
    "How long",
    "I see 60 seconds.",
    "Then I wrote it down.",
  ]);
  await expect(lines(page)).toHaveText(["Read 1 file", "Read 1 file"]);
  expect(await documents(ws)).toEqual(["Longer waits"]);
  // What one of them has read isn't told to the other.
  const [first] = openai.asked;
  expect(JSON.stringify(first?.input)).toContain("I see 60 seconds.");
  expect(JSON.stringify(first?.input)).not.toContain("waits = [60]");

  // Without an agent on that plan nothing is said of it.
  await ws.call("agent.archive", { id: sol });
  await openSettings(ws);
  await expect(main(page)).toContainText(
    "What they read is sent to Anthropic.",
  );
  await expect(training(page)).toHaveCount(0);
});

test("asked_for_the_plan: an agent on a plan is asked for it like any other, and writes it", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  const tool = new ClaudeTool(ws.goober);
  await tool.is(ON_MAX);
  await ws.call("claude_plan.set_enabled", { enabled: true });
  await openai.signIn(ws);
  const make = async (name: string, provider: string, model: string) => {
    const handle = name.toLowerCase();
    const params = { handle, name, provider, model };
    return (await ws.call("agent.create", params)).agent.id;
  };
  const margo = await make("Margo", "claude_plan", "sonnet");
  const sol = await make("Sol", "chatgpt", "gpt-sol");
  await shop(ws);
  const { project } = await ws.project([margo, sol], {}, "on");
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Waits",
  });
  await ws.open("projects", "session", session);
  await tool.reply(looks(FILES, [LOOK], "I see 60 seconds."));
  await say(ws, session, "How long do we wait?");

  await openPlan(ws, session);
  const plan = page.locator(".plan");
  await expect(page.locator("[data-cant-write]")).toHaveCount(0);
  // Whoever hasn't heard any of it yet brings another company, and that is said first.
  await button(page, "Ask another agent").click();
  const menu = page.locator(".work-popover");
  await expect(menu).toContainText(
    "Everything said here so far goes there too.",
  );
  await expect(menu).toContainText(TRAINING);
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await tool.reply(
    looks([...FILES, ...DOCUMENTS], [WRITE], "It is written down."),
  );
  await plan.getByRole("button", { name: /^Ask .*Margo.* to write/ }).click();
  await expect(docsOn(page)).toContainText("Version 1 by Margo");
  await expect(docsOn(page)).toContainText("Wait for two minutes.");
  await ws.quiet(session);
  expect(await documents(ws)).toEqual(["Longer waits"]);

  // Where the user lets an agent read them it says whose settings hold for that.
  await ws.open("agents", sol);
  const writes = page.getByRole("checkbox", { name: /write plan documents/ });
  await expect(writes).toHaveAccessibleDescription(
    `${TRAINING} How to opt out`,
  );
  await writes.click();
  await expect(main(page)).toContainText("What it reads is sent to OpenAI.");
  await expect(training(page).getByRole("link")).toHaveAttribute(
    "href",
    OPT_OUT,
  );
  expect(await violations(page)).toEqual([]);
  await ws.open("agents", margo);
  await expect(writes).toBeChecked();
  await expect(training(page)).toHaveCount(0);
});
