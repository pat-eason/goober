// From the first screen to the first answer, for somebody who has just installed
// the app: what is left to do, what each step says, and the way back from it.

import { chmod, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { ListedModel } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { TEST_ENGINE } from "./goober.ts";
import { SlowGit } from "./slow-git.ts";
import { Installed } from "./stand-ins.ts";
import { TOOL } from "./tools.ts";
import {
  checkout,
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const main = (page: Page) => page.getByRole("main");
const heading = (page: Page) => page.locator("main h1");
const hash = (page: Page) => page.evaluate(() => location.hash);
const link = (page: Page, name: string | RegExp) =>
  main(page).getByRole("link", { name });
const button = (page: Page, name: string | RegExp) =>
  main(page).getByRole("button", { name });
const field = (page: Page, name: string) =>
  page.getByRole("textbox", { name, exact: true });
const step = (page: Page, id: string) => page.locator(`[data-step="${id}"]`);
const model = (page: Page, name: string) =>
  page.getByRole("radio", { name: new RegExp(`^${name}( |$)`) });
const box = (page: Page) => page.locator(".home-card textarea");

const ASKS = "What are you working on?";
const MODELS = "Where do your agents get their models?";
const CHOSEN = {
  burst_ask: { micro_usd: 2_000_000 },
  daily_stop: { micro_usd: 10_000_000 },
};
const NOT_CHOSEN = { burst_ask: null, daily_stop: null };

const addKey = (
  ws: Workspace,
  provider: "anthropic" | "openai" | "fireworks",
) => ws.call("secrets.set", { provider, key: "x" });

const agentsIn = async (ws: Workspace) =>
  (await ws.call("agent.list", {})).items;

/** The app shows a change before the engine has it. */
const stored = <T>(ask: () => Promise<T>) => expect.poll(ask);

/** Name it, take what is chosen, and add it. */
async function addAgent(page: Page, name: string): Promise<void> {
  await field(page, "Name").fill(name);
  await button(page, new RegExp(`^Add .*${name}`)).click();
}

// The model of an agent ------------------------------------------------------------

test("new_agent_button: it is in view, however many models there are", async ({
  ws,
}) => {
  const { page } = ws;
  for (const provider of ["anthropic", "openai", "fireworks"] as const)
    await addKey(ws, provider);
  await ws.open("agents", "new");
  const add = button(page, /^Add (?!a )/);
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
  ] as const) {
    await toSize(ws, width, height);
    await expect(add).toBeInViewport({ ratio: 1 });
    // Whatever has the keyboard isn't behind it.
    const last = page.getByRole("textbox", { name: /^Personality/ });
    await model(page, "Another model").focus();
    await last.focus();
    const [field, foot] = await Promise.all([
      last.boundingBox(),
      add.boundingBox(),
    ]);
    expect((field?.y ?? 0) + (field?.height ?? 0)).toBeLessThanOrEqual(
      foot?.y ?? 0,
    );
  }
});

test("model_list: each company's models by name, and any other one by its id", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.call("limits.set", CHOSEN);
  for (const [provider, label] of [
    ["anthropic", "Anthropic"],
    ["openai", "OpenAI"],
    ["fireworks", "Fireworks"],
  ] as const) {
    const { models } = await ws.call("models.list", { provider });
    expect(models.filter(({ usual }) => usual)).toHaveLength(1);
    const usual = models.find(({ usual }) => usual) as ListedModel;
    const other = models.find(({ usual }) => !usual) as ListedModel;
    await addKey(ws, provider);
    await ws.open("agents");
    await ws.open("agents", "new");
    const mine = page.getByRole("group", { name: `Your ${label} key` });
    await expect(mine).toContainText(usual.name);
    await expect(mine).toContainText("Usually the right one");
    // The one of the first company is chosen, and the user can take another.
    if (provider === "anthropic")
      await expect(model(page, usual.name)).toBeChecked();
    await button(page, `Show all ${models.length} from ${label}`).click();
    for (const { name } of models) await expect(mine).toContainText(name);
    await mine.getByText(other.name, { exact: true }).click();
    await addAgent(page, `Of ${label}`);
    await expect(heading(page)).toContainText(`Of ${label}`);
    await expect(main(page)).toContainText(other.name);
    const made = (await agentsIn(ws)).at(-1);
    expect(made).toMatchObject({ provider, model: other.id });
  }

  // One that Goober has never heard of.
  await ws.open("agents", "new");
  await model(page, "Another model").check();
  const from = page.getByLabel("Where its model comes from");
  // Behind a LiteLLM can be any company, so its models are chosen on its page.
  await expect(from.locator("option")).toHaveText([
    "Anthropic",
    "OpenAI",
    "Fireworks",
  ]);
  await from.selectOption("openai");
  await field(page, "The model's id").fill("gpt-of-tomorrow");
  await addAgent(page, "Next");
  await expect(heading(page)).toContainText("Next");
  const next = (await agentsIn(ws)).at(-1);
  expect(next).toMatchObject({ provider: "openai", model: "gpt-of-tomorrow" });
  // Its price is asked for before it can answer, as for any such model.
  await ws.project([next?.id ?? ""]);
  await ws.open("projects", "new-session");
  await expect(page.locator("[data-need]")).toContainText(
    /doesn't know what \S?Next/,
  );
  expect(await ws.requests()).toEqual([]);
});

test("model_typed_name: what a model is called leads to its id", async ({
  ws,
}) => {
  const { page } = ws;
  await addKey(ws, "anthropic");
  await ws.open("agents", "new");
  const id = field(page, "The model's id");
  for (const [typed, name] of [
    ["Claude Opus", "Claude Opus 5.6"],
    ["claude opus 5.5", "Claude Opus 5.5"],
    ["gpt 6.2", "GPT-6.2 Sol"],
  ] as const) {
    await model(page, "Another model").check();
    await id.fill(typed);
    await expect(main(page)).toContainText(`Did you mean ${name}?`);
    await button(page, `Use ${name}`).click();
    await expect(model(page, name)).toBeChecked();
    await expect(model(page, name)).toBeFocused();
  }
  await addAgent(page, "Margo");
  await expect(heading(page)).toContainText("Margo");
  expect((await agentsIn(ws))[0]).toMatchObject({
    provider: "openai",
    model: "gpt-6.2-sol",
  });

  // Nothing is guessed at where nothing fits.
  await ws.open("agents", "new");
  await field(page, "Name").fill("Finch");
  await model(page, "Another model").check();
  await id.fill("my own thing");
  await expect(page.getByText("Did you mean")).toHaveCount(0);
  await button(page, /^Add .*Finch/).click();
  await expect(id).toHaveAccessibleDescription(
    /Enter the provider's own id of the model, without spaces/,
  );
  await expect(page.getByText("Did you mean")).toHaveCount(0);
  expect(await agentsIn(ws)).toHaveLength(1);
});

test("model_list_age: it says from which day it is, and when that is long ago", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, margo } = await ws.talk();
  const { models } = await ws.call("models.list", { provider: "anthropic" });
  const day = models
    .map(({ as_of }) => as_of)
    .sort()
    .at(-1) as string;
  const asked: string[] = [];
  page.on("request", (request) => asked.push(request.url()));
  // The page can reach nobody. That it doesn't try either is said here.
  page.on("console", (said) => {
    if (/Content Security Policy/i.test(said.text())) asked.push(said.text());
  });
  const named = new Intl.DateTimeFormat("en-US", {
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  }).format(Date.parse(day));
  for (const days of [0, 61]) {
    const noon = new Date(`${day}T12:00:00`);
    noon.setDate(noon.getDate() + days);
    await page.clock.setFixedTime(noon);
    await ws.open("agents");
    await ws.open("agents", "new");
    const list = page.getByRole("group", { name: "Model", exact: true });
    await expect(list).toContainText(`as of ${named}`);
    const old = list.getByText(
      `This list is ${days} days old. Another model works too.`,
    );
    await expect(old).toHaveCount(days === 0 ? 0 : 1);
    await model(page, "Another model").check();
    await expect(field(page, "The model's id")).toBeVisible();
  }
  // What comes with the app, such as a font, is not the network.
  expect(asked.filter((url) => !url.startsWith("app:"))).toEqual([]);
  expect(await ws.requests()).toEqual([]);

  // One that the company has taken away in the meantime.
  await ws.script([{ error: { code: "model_not_found" } }]);
  await ws.open("projects", "session", session);
  await ws.call("session.send_message", { session_id: session, text: "Hm?" });
  await link(page, "Change the model").click();
  // The conversation is in the address, for the way back.
  const from = `projects/session/${session}`;
  expect(await hash(page)).toBe(`#/agents/${margo}/model/${from}`);
  await expect(model(page, "Claude Opus 5.5")).toBeFocused();
  await model(page, "Claude Sonnet 5.6").check();
  await button(page, "Use Claude Sonnet 5.6").click();
  await expect(button(page, "Change model")).toBeFocused();
  await stored(async () => (await agentsIn(ws))[0]?.model).toBe(
    "claude-sonnet-5-6",
  );
  await main(page)
    .getByRole("link", { name: /^Back to / })
    .click();
  expect(await hash(page)).toBe(`#/${from}`);
});

// Who takes part -------------------------------------------------------------------

test("who_takes_part: they are named, and one who is made on the way joins", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.call("limits.set", CHOSEN);
  await addKey(ws, "anthropic");
  const nobody = page.getByText("Nobody would answer");
  const who = page.getByRole("group", { name: "Who takes part" });

  await ws.open("projects", "new-channel");
  await field(page, "Name").fill("Growth");
  await expect(nobody).toHaveCount(0);
  await expect(who.getByRole("link")).toHaveCount(1);
  await who.getByRole("link", { name: "New agent" }).click();
  await expect(main(page)).toContainText("channel that you are making");
  await addAgent(page, "Margo");
  await expect(heading(page)).toHaveText("New channel");
  await expect(field(page, "Name")).toHaveValue("Growth");
  await expect(who).toContainText(/Margo\S? answers when you don't mention/);
  await expect(nobody).toHaveCount(0);
  const margo = who.getByRole("checkbox", { name: /Margo/ });
  await margo.uncheck();
  await expect(nobody).toBeVisible();
  await margo.check();
  await button(page, "Add channel").click();
  await expect(heading(page)).toContainText("Growth");
  const [channel] = (await ws.call("channel.list", {})).items;
  const [first] = await agentsIn(ws);
  expect(channel?.agents).toEqual([first?.id]);
  expect(await ws.requests()).toEqual([]);
});

test("who_takes_part: the same where a session begins", async ({ ws }) => {
  const { page } = ws;
  await ws.call("limits.set", CHOSEN);
  await addKey(ws, "anthropic");
  const { channel } = await ws.project([]);
  const who = page.getByRole("group", { name: "Who takes part" });
  await ws.open("projects", "new-session");
  await expect(who).toHaveCount(0);
  await box(page).fill("Where do we start?");
  // One is offered there, and the user can make another one.
  await link(page, /^Change \S?Planner/).click();
  await expect(main(page)).toContainText(/joins \S?Growth/);
  await addAgent(page, "Finch");
  await expect(who.getByRole("button", { name: "Finch" })).toBeVisible();
  await expect(box(page)).toHaveValue("Where do we start?");
  const members = async () =>
    (await ws.call("channel.get", { id: channel })).agents;
  await stored(members).toHaveLength(1);
  expect(await ws.requests()).toEqual([]);
});

test("agent_joins_where_made: a channel, a project, or the session, and back there", async ({
  ws,
}) => {
  const { page } = ws;
  const { project, session, margo, finch } = await ws.talk();
  const { channel_id: channel } = await ws.call("project.get", { id: project });
  const named = async (name: string) =>
    (await agentsIn(ws)).find((it) => JSON.stringify(it.name).includes(name))
      ?.id as string;

  await ws.open("projects", "channel", channel);
  await link(page, "New agent").click();
  await expect(main(page)).toContainText(/The agent joins \S?Growth/);
  await addAgent(page, "Otis");
  await expect(heading(page)).toContainText("Growth");
  expect(await hash(page)).toBe(`#/projects/channel/${channel}`);
  const inChannel = async () =>
    (await ws.call("channel.get", { id: channel })).agents;
  await stored(inChannel).toEqual([margo, finch, await named("Otis")]);

  await ws.open("projects", "project", project, "settings");
  await button(page, "Add agent").click();
  await link(page, "New agent").click();
  await expect(main(page)).toContainText(/checkout\S?, and no other project/);
  await addAgent(page, "Wren");
  await expect
    .poll(() => hash(page))
    .toBe(`#/projects/project/${project}/settings`);
  const inProject = async () =>
    (await ws.call("project.get", { id: project })).agents;
  await stored(inProject).toEqual([await named("Wren")]);

  // Its provider has had nothing of the session, so that is said before it can
  // be asked anything.
  await addKey(ws, "openai");
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", { session_id: session, text: "Hm?" });
  await ws.quiet(session);
  const before = (await ws.requests()).length;
  await ws.open("projects", "session", session);
  await button(page, "Add agent").click();
  await link(page, "New agent").click();
  await model(page, "GPT-6.2 Sol").check();
  await expect(main(page)).toContainText("goes to OpenAI then");
  await addAgent(page, "Ada");
  await expect.poll(() => hash(page)).toBe(`#/projects/session/${session}`);
  const notice = page.locator('[data-bar="joined"]');
  await expect(notice).toContainText(/Ada\S? answers through OpenAI/);
  const inSession = async () =>
    (await ws.call("session.get", { id: session })).agents;
  await stored(inSession).toEqual([margo, finch, await named("Ada")]);
  expect(await ws.requests()).toHaveLength(before);
  await notice.getByRole("button", { name: "Got it" }).click();
  await expect(notice).toHaveCount(0);
});

// What is left ---------------------------------------------------------------------

test("setup_left: one thing at a time, and it is gone with the first answer", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.folderDialog(await ws.folder("shop"));
  const left = async (done: number, next: string) => {
    await expect(page.locator('[data-state="done"]')).toHaveCount(done);
    await expect(page.locator('[data-state="next"]')).toHaveCount(1);
    await expect(step(page, next)).toHaveAttribute("data-state", "next");
    // The one button that stands out leads to the one thing to do.
    const buttons = main(page).locator(".button-main");
    await expect(buttons).toHaveText(["Plan this"]);
    return buttons;
  };
  await expect(heading(page)).toHaveText(ASKS);
  await expect(main(page)).not.toContainText("is ready");
  await expect(main(page)).not.toContainText(/\d\.\d+\.\d/);
  expect(await violations(page)).toEqual([]);

  await box(page).fill("Where do we start?");
  await (await left(0, "project")).click();
  await expect(heading(page)).toHaveText("New project");
  await expect(main(page)).toContainText("1 of 3");
  await page.getByRole("radio", { name: /^A folder/ }).check();
  await button(page, "Choose folder").click();
  await expect(field(page, "Project name")).toHaveValue("Where do we start");
  await button(page, "Create project").click();

  // Straight on to the next one, and "Not now" leads to what is left.
  await expect(heading(page)).toHaveText(MODELS);
  await expect(main(page)).toContainText("2 of 3");
  await link(page, "Not now").click();
  await (await left(1, "model")).click();
  await button(page, "Add a key").click();
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Limits");
  await expect(main(page)).toContainText("3 of 3");
  await link(page, "Not now").click();
  await left(2, "limits");
  await expect(step(page, "model")).toContainText("Models, done");
  await expect(step(page, "model").locator("svg")).toBeVisible();
  await expect(link(page, "Change models")).toHaveAttribute(
    "title",
    "Your Anthropic key.",
  );
  // Whoever comes back goes on with Return.
  await expect(box(page)).toBeFocused();
  await page.keyboard.press("Enter");
  // The button says what it does, also when there would be no limit at all.
  const each = page.getByRole("checkbox", { name: /^(Ask|Stop)/ });
  await expect(each).toHaveCount(2);
  for (const limit of await each.all()) await limit.uncheck();
  await expect(button(page, "Go on without limits")).toBeVisible();
  await expect(main(page)).toContainText("nothing stops spending");
  for (const limit of await each.all()) await limit.check();
  await button(page, "Use these limits").click();
  await expect(box(page)).toBeFocused();
  await expect(main(page)).toContainText("That's all Goober needs.");
  await expect(link(page, "Change limits")).toHaveAttribute(
    "title",
    "Ask after $2 for one message, stop after $10 a day.",
  );
  await expect(page.locator('[data-state="done"]')).toHaveCount(3);
  await expect(page.getByRole("region", { name: "Your work" })).toHaveCount(0);
  expect(await violations(page)).toEqual([]);

  await ws.script([{ text: ["With the prices."] }]);
  await page.keyboard.press("Enter");
  await ws.quiet(await ws.begun());
  await ws.open("home");
  await expect(box(page)).toBeVisible();
  await expect(page.getByRole("region", { name: "Your work" })).toBeVisible();
  await expect(page.locator("[data-step]")).toHaveCount(0);
});

test("tool_without_agents: a coding tool runs without an agent, a key or a limit", async ({
  ws,
}) => {
  await new Installed(ws).install("claude");
  const { page } = ws;
  await ws.folderDialog(await checkout(ws, "shop"));
  await expect(heading(page)).toHaveText(ASKS);
  const other = link(page, "Open a coding tool");
  await expect(other).toBeInViewport({ ratio: 1 });
  expect(await violations(page)).toEqual([]);

  await other.click();
  await expect(heading(page)).toHaveText("New project");
  // Nothing was asked for on the way, and nothing says that something is missing.
  await expect(page.locator(".step-where")).toHaveCount(0);
  await button(page, "Add a repository").click();
  await expect(page.getByRole("radio", { name: TOOL })).toBeChecked();
  await expect(field(page, "Project name")).toHaveValue("shop");
  await field(page, "Project name").fill("Gift cards");
  await page.keyboard.press("Enter");
  const runs = async () => (await ws.call("coding_run.list", {})).items;
  await expect.poll(async () => (await runs()).length).toBe(1);
  await expect(heading(page)).toHaveText("Gift cards");
  await expect(
    page.locator(".tab-bar").getByRole("tab", { name: new RegExp(TOOL) }),
  ).toHaveAttribute("aria-selected", "true");
  expect(await agentsIn(ws)).toEqual([]);
  expect(await ws.requests()).toEqual([]);
  expect(await ws.call("limits.get", {})).toMatchObject(NOT_CHOSEN);

  // Nobody can be asked about it yet, and the page says who is missing.
  await page.locator(".tab-bar [role=tab]").first().click();
  await expect(link(page, "New agent")).toBeVisible();
  expect(await violations(page)).toEqual([]);

  // From here on the next one begins beside the list of all work, with the same
  // button on Home and on the page of all projects.
  for (const [place, list] of [
    ["home", ".home-work"],
    ["projects", ".page"],
  ] as const) {
    await ws.open(place);
    const next = page.locator(list).getByRole("link", { name: "New project" });
    await expect(next).toHaveCount(1);
    await expect(next).toHaveAttribute("href", "#/projects/new-project");
    await expect(other).toHaveCount(0);
    expect(await violations(page)).toEqual([]);
  }
});

test("tool_without_agents: without one the form says so, and leads to them", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.folderDialog(await checkout(ws, "shop"));
  await link(page, "Open a coding tool").click();
  await button(page, "Add a repository").click();
  const then = page.getByRole("group", { name: "Then open" });
  await expect(then).toContainText("No coding tool was found on this Mac.");
  await expect(then.getByRole("radio", { checked: true })).toHaveAccessibleName(
    "Terminal",
  );
  await link(page, "Set one up").click();
  await expect(heading(page)).toHaveText("Coding tools");
});

test("limits_first: two suggestions, and nothing is chosen before the click", async ({
  ws,
}) => {
  const { page } = ws;
  const { agent } = await ws.call("agent.create", {
    handle: "margo",
    name: "Margo",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  await addKey(ws, "anthropic");
  const { project } = await ws.project([agent.id]);
  const text = "Where do we start?";
  const start = button(page, /^Start your session in \S?checkout/);
  const ask = page.getByLabel("Ask me after, dollars for one message");
  const day = page.getByLabel("Stop after, dollars a day");

  await ws.open("projects", "new-session", project);
  await box(page).fill(text);
  await button(page, "Start").click();
  await expect(heading(page)).toHaveText("One step before your session starts");
  await expect(main(page)).toContainText(
    /Margo\S? answers with your Anthropic key, so every reply costs money/,
  );
  await expect(main(page)).toContainText(
    /message to \S?checkout\S? waits here/,
  );
  await expect(main(page)).toContainText(text);
  await expect(main(page)).toContainText("Suggested limits.");
  await expect(ask).toHaveValue("2.00");
  await expect(day).toHaveValue("10.00");
  await expect(start).toHaveCount(1);
  expect(await violations(page)).toEqual([]);

  // Shown is not chosen, neither for the engine nor for a call that costs.
  expect(await ws.call("limits.get", {})).toEqual(NOT_CHOSEN);
  const { id: session_id } = await ws.call("session.create", {
    project_id: project,
  });
  const refused = await ws.goober.call("session.send_message", {
    session_id,
    text,
  });
  expect(refused).toMatchObject({ error: { code: "limits_not_set" } });
  expect(await ws.requests()).toEqual([]);

  // Not now: the message stays, and nothing was chosen by looking at it.
  await link(page, "Not now. Keep the message").click();
  await expect(box(page)).toHaveValue(text);
  expect(await ws.call("limits.get", {})).toEqual(NOT_CHOSEN);
  await button(page, "Start").click();

  // What cannot be an amount is said, and nothing is stored.
  await ask.fill("a lot");
  await start.click();
  await expect(ask).toBeFocused();
  await expect(main(page)).toContainText("Enter an amount such as 2.50");
  expect(await ws.call("limits.get", {})).toEqual(NOT_CHOSEN);

  await ask.fill("0.50");
  await page.getByRole("checkbox", { name: /^Stop after/ }).uncheck();
  await ws.script([{ text: ["With the prices."] }]);
  await start.click();
  const session = await ws.begun();
  await ws.quiet(session);
  await expect(main(page)).toContainText(text);
  await expect(main(page)).toContainText("With the prices.");
  expect(await ws.call("limits.get", {})).toEqual({
    burst_ask: { micro_usd: 500_000 },
    daily_stop: "off",
  });
  expect(await ws.requests()).toHaveLength(1);
});

test("new_session_from_project: it opens the conversation, and nobody is asked anything", async ({
  ws,
}) => {
  const { page } = ws;
  const { agent } = await ws.call("agent.create", {
    handle: "margo",
    name: "Margo",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  await addKey(ws, "anthropic");
  await ws.script([{ text: ["Here."] }, { text: ["There."] }]);
  const { project } = await ws.project([agent.id]);
  const mine = link(page, "New session");
  const first = field(page, "Message for a new session");
  const count = async () => (await ws.call("session.list", {})).items.length;

  // It opens at once, and there is no session before the first message.
  await ws.open("projects", "project", project, "page");
  await expect(page.getByText("New session", { exact: true })).toHaveCount(1);
  await mine.click();
  await expect(first).toBeFocused();
  expect(await count()).toBe(0);

  // The limits come first, and their button does what the first one was for.
  await page.keyboard.type("Where do we start?");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("One step before your session starts");
  expect(await count()).toBe(0);
  expect(await ws.requests()).toEqual([]);
  await button(page, /^Start your session in \S?checkout/).click();
  await ws.quiet(await ws.begun());
  await stored(count).toBe(1);
  expect(await ws.call("limits.get", {})).toEqual(CHOSEN);

  // With both chosen there is nothing in between.
  await ws.open("projects", "project", project, "page");
  await mine.click();
  await expect(first).toBeFocused();
  await expect(first).toHaveValue("");
  await page.keyboard.type("And then?");
  await page.keyboard.press("Enter");
  await ws.quiet(await ws.begun());
  await stored(count).toBe(2);
  const [session] = (await ws.call("session.list", {})).items;
  expect(session).toMatchObject({ project_id: project, agents: [agent.id] });
  expect(await ws.requests()).toHaveLength(2);

  // The button of the whole app still asks which project and who.
  await ws.open("agents");
  await page.locator(".top-bar").getByText("New session").click();
  await expect(page.getByLabel("Project", { exact: true })).toBeVisible();
  await expect(box(page)).toBeFocused();
  expect(await count()).toBe(2);
});

// What is made ---------------------------------------------------------------------

test("new_project: named after the repository, folded, and the button in view", async ({
  ws,
}) => {
  const { page } = ws;
  const canary = "echo canary-from-the-repository";
  const folder = await checkout(ws, "shop");
  for (const file of ["package.json", "goober.json", ".goober.json"])
    await writeFile(
      join(folder, file),
      JSON.stringify({ setup: canary, scripts: { setup: canary } }),
    );
  await ws.folderDialog(folder);
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
  ] as const) {
    await toSize(ws, width, height);
    await ws.open("home");
    // The way that Home leads there, which has one more line above the form.
    await ws.open("projects", "new-project", "any", "home");
    await expect(link(page, /^Back to Home/)).toBeVisible();
    // The repository is there the second time.
    if (width === 1440) await button(page, "Add a repository").click();
    await expect(field(page, "Project name")).toHaveValue("shop");
    // The first channel is made with it, and isn't asked about.
    await expect(field(page, "Channel")).toHaveCount(0);
    const setup = page.locator("details.setup-box");
    await expect(setup.locator("summary")).toContainText("Setup (optional)");
    await expect(setup).not.toHaveAttribute("open");
    await expect(button(page, "Create project")).toBeInViewport({ ratio: 1 });
    await setup.locator("summary").click();
    await expect(setup.locator("textarea").first()).toHaveValue("");
    const fields = await page
      .locator("main input, main textarea")
      .evaluateAll((all) => all.map((it) => (it as HTMLInputElement).value));
    expect(fields.join(" ")).not.toContain("canary");
    await expect(main(page)).not.toContainText("canary");
    expect(await violations(page)).toEqual([]);
  }
  await button(page, "Create project").click();
  // It didn't come from a step before, so this is where what is left is said.
  await expect(heading(page)).toHaveText(ASKS);
  await expect(step(page, "project")).toHaveAttribute("data-state", "done");
  await expect(step(page, "model")).toHaveAttribute("data-state", "next");
  const [project] = (await ws.call("project.list", {})).items;
  const [channel] = (await ws.call("channel.list", {})).items;
  expect(channel?.name).toEqual({ text: "Work" });
  expect(project?.channel_id).toBe(channel?.id);

  // There is a branch of that name now, so the next one gets another.
  await ws.open("projects", "new-project");
  await expect(field(page, "Project name")).toHaveValue("shop 2");
});

test("new_project_preview: an open session, the one used last, or that there is none", async ({
  ws,
}) => {
  const { page } = ws;
  const { project, session: first } = await ws.talk("Used last");
  const make = async (title: string) =>
    (await ws.call("session.create", { project_id: project, title })).id;
  await make("Newer");
  const closed = await make("Closed");
  await ws.call("session.close", { id: closed });
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", { session_id: first, text: "Hm?" });
  await ws.quiet(first);
  await ws.open("projects", "project", project, "settings");
  const preview = page.locator(".identity-preview");
  await expect(preview).toContainText("Used last");
  await expect(preview).not.toContainText("Closed");
  for (const { id, state } of (await ws.call("session.list", {})).items)
    if (state === "open") await ws.call("session.close", { id });
  await expect(preview).toContainText("No session is open in this project.");
});

test("first_field: the cursor is where the typing begins, and the page has its name", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await ws.talk();
  const form = (name: string) => page.getByRole("form", { name, exact: true });
  await ws.open("projects", "new-channel");
  await expect(field(page, "Name")).toBeFocused();
  await expect(form("New channel")).toContainText("Name");
  await ws.open("agents", "new");
  await expect(field(page, "Name")).toBeFocused();
  await expect(form("New agent")).toContainText("Name");

  await ws.folderDialog(await checkout(ws, "store"));
  await ws.open("projects", "new-project");
  // There is nothing to type yet.
  await expect(button(page, "Add a repository")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(field(page, "Project name")).toBeFocused();
  await expect(form("New project")).toContainText("Project name");

  await ws.call("agent.create", {
    handle: "otis",
    name: "Otis",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  await ws.open("projects", "session", session);
  await button(page, "Add agent").click();
  await expect(page.getByLabel("Who joins")).toBeFocused();
});

test("handle_and_errors: a free handle, and everything that is wrong at once", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.onboard();
  await ws.open("agents", "new");
  const name = field(page, "Name");
  const handle = field(page, "Handle");
  await name.fill("Margo");
  await expect(handle).toHaveValue("margo2");
  await name.fill("Dr. Élodie Finch");
  await expect(handle).toHaveValue(/^[a-z][a-z0-9_-]+$/);
  // One that the user typed is theirs.
  await handle.fill("margo");
  await name.fill("Otis");
  await expect(handle).toHaveValue("margo");

  await name.fill(" ");
  await model(page, "Another model").check();
  await field(page, "The model's id").fill("two words");
  await button(page, "Add agent").click();
  const said = (of: Locator) => expect(of).toHaveAccessibleDescription(/\./);
  for (const wrong of [name, handle, field(page, "The model's id")]) {
    await expect(wrong).toHaveAttribute("aria-invalid", "true");
    await said(wrong);
  }
  await expect(name).toHaveAccessibleDescription(/It needs a name/);
  await expect(handle).toHaveAccessibleDescription(/already uses @margo/);
  await expect(name).toBeFocused();
  // Each goes as soon as it is right.
  await name.fill("Otis");
  await expect(name).not.toHaveAttribute("aria-invalid");
  await expect(handle).toHaveAttribute("aria-invalid", "true");
  expect(await agentsIn(ws)).toHaveLength(1);
});

test("add_key: straight to the field, and back to the message", async ({
  ws,
}) => {
  const { page } = ws;
  const { finch, project } = await ws.answered();
  await ws.call("secrets.delete", { provider: "fireworks" });
  const key = page.getByLabel("Fireworks key", { exact: true });

  await ws.open("agents", finch);
  await link(page, "Add key").click();
  await expect(key).toBeFocused();

  // From Home, with a message that cannot be sent yet.
  await ws.open("home");
  const text = "Where do we start?";
  const who = page.getByRole("group", { name: "Who takes part" });
  const pressed = who.getByRole("button", { pressed: true });
  await who.getByRole("button", { name: "Margo" }).click();
  await expect(pressed).toHaveText([/Finch/]);
  await box(page).fill(text);
  const need = page.locator("[data-need]");
  await expect(need).toHaveAttribute("data-need", "no_key");
  await need.getByRole("link").click();
  await expect(key).toBeFocused();
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  const back = link(page, "Back to your message");
  await expect(back.last()).toBeFocused();
  // What was chosen is only in memory. The message is with the other drafts.
  const kept = await page.evaluate(() => JSON.stringify(localStorage));
  for (const id of [finch, project]) expect(kept).not.toContain(id);
  await page.keyboard.press("Enter");
  await expect(box(page)).toHaveValue(text);
  await expect(pressed).toHaveText([/Finch/]);
  await expect(page.getByLabel("Project", { exact: true })).toHaveValue(
    project,
  );
  await expect(need).toHaveCount(0);
  await expect(button(page, "Start")).toBeEnabled();
});

test("home_notice_clears: it is gone once the engine is there, and not before", async ({
  ws,
}) => {
  const { goober } = ws;
  await ws.answered();
  await goober.close();
  await goober.stopEngine();
  // An engine that does not come back as long as there is this file.
  const [down, engine] = [join(goober.dir, "down"), join(goober.dir, "engine")];
  await writeFile(
    engine,
    `#!/bin/sh\n[ -e '${down}' ] && exit 1\nexec '${TEST_ENGINE}' "$@"\n`,
  );
  await chmod(engine, 0o755);
  await goober.launch({ engine, env: { SHELL: "/bin/zsh" } });
  await goober.connected();
  const { page } = ws;
  // The engine for tests keeps its keys in memory.
  await addKey(ws, "anthropic");
  await addKey(ws, "fireworks");
  await ws.open("settings");
  await ws.open("home");
  await box(page).fill("Where do we start?");
  await expect(page.locator("[data-need]")).toHaveCount(0);
  await expect(button(page, "Start")).toBeEnabled();
  await writeFile(down, "");
  await goober.stopEngine();
  await expect(page.locator(".connection")).not.toHaveText("Connected");
  await button(page, "Start").click();
  const notice = main(page).getByText(
    "Not started. Goober isn't connected to its engine right now.",
  );
  await expect(notice).toBeVisible();
  // It is still true after a while.
  await page.waitForTimeout(1_000);
  await expect(notice).toBeVisible();
  await rm(down);
  await goober.connected();
  await expect(notice).toHaveCount(0, { timeout: 2_000 });
  await expect(box(page)).toHaveValue("Where do we start?");
});

// Where the app opens --------------------------------------------------------------

test("place_kept: the app opens where the user was, or on Home when that is gone", async ({
  ws,
}) => {
  test.slow();
  const { session, project, margo } = await ws.answered();
  const { channel_id } = await ws.call("project.get", { id: project });
  const kept = async () =>
    (await ws.call("settings.get", { keys: ["ui.last_place"] }))[
      "ui.last_place"
    ];
  const goes = async (parts: string[], place: string) => {
    await ws.open(...parts);
    await stored(kept).toBe(place);
  };
  // A form is no place, and neither is what is around a thing.
  await goes(["agents", margo], `agent/${margo}`);
  await ws.open("agents", "new");
  await goes(["projects", "channel", channel_id], `channel/${channel_id}`);
  await goes(
    ["projects", "project", project, "settings"],
    `project/${project}`,
  );
  await goes(["projects", "session", session], `session/${session}`);

  await ws.restart();
  await expect(heading(ws.page)).toHaveText("Payment step");
  expect(await hash(ws.page)).toBe(`#/projects/session/${session}`);

  // With its project in the Trash, and with a session that is not there.
  const { channel, repo } = await inRepository(ws);
  await goes(["projects", "project", repo], `project/${repo}`);
  await ws.restart();
  // Without a session it is where the first one begins.
  await expect.poll(() => hash(ws.page)).toBe(`#/projects/project/${repo}/new`);
  await ws.open("projects", "project", repo, "page");
  await button(ws.page, "Move workspace to the Trash").click();
  await ws.page
    .getByRole("dialog")
    .getByRole("button", { name: "Move to the Trash" })
    .click();
  await expect(ws.page.locator("[data-workspace]")).toHaveAttribute(
    "data-workspace",
    "trashed",
  );
  await ws.restart();
  await expect(ws.page.locator(".home-card")).toBeVisible();
  expect(await hash(ws.page)).toBe("");
  await ws.call("settings.set", {
    key: "ui.last_place",
    value: `session/${channel}`,
  });
  await ws.restart();
  await expect(ws.page.locator(".home-card")).toBeVisible();
  expect(await hash(ws.page)).toBe("");
});

/** A project with a branch of its own, and the page of it if it is `watched`. */
async function inRepository(ws: Workspace, watched = false) {
  const { id: channel } = await ws.call("channel.create", {
    name: "Side",
    agents: [],
  });
  const { page } = ws;
  const store = await checkout(ws, "store");
  const slow = await SlowGit.hold(ws, store);
  await ws.folderDialog(store);
  await ws.open("projects", "new-project", channel);
  await button(page, "Add a repository").click();
  await button(page, "Create project").click();
  // It leads to where the first session begins: #/projects/project/<id>/new.
  await expect(heading(page)).toHaveText("New session");
  const repo = (await hash(page)).split("/")[3] as string;
  if (watched) await link(page, "Details").click();
  await slow.works();
  const state = async () =>
    (await ws.call("project.get", { id: repo })).workspace.state;
  await expect.poll(state).toBe("ready");
  return { channel, repo };
}

test("all_channels_archived: the sidebar says so, and where they are", async ({
  ws,
}) => {
  const { page } = ws;
  const { channel } = await ws.project();
  const sidebar = page.getByRole("navigation", { name: "Workspace" });
  await ws.call("channel.archive", { id: channel });
  await expect(sidebar).toContainText("All your channels are archived");
  await expect(sidebar).not.toContainText("will be here");
  const offered = sidebar.getByRole("link");
  await expect(offered).toHaveText([
    "Show archived",
    "New project",
    "New channel",
  ]);
  // The screen beside it can come later.
  await expect(heading(page)).toBeVisible();
  expect(await violations(page)).toEqual([]);
  await offered.first().click();
  await expect(main(page)).toContainText("Growth");
});

test("home_shortcut: the menu leads Home from every screen", async ({ ws }) => {
  const { page } = ws;
  const { session, project } = await ws.answered();
  const choose = () =>
    ws.goober.app.evaluate(({ Menu }) => {
      const item = Menu.getApplicationMenu()?.getMenuItemById("home");
      item?.click();
      return [item?.label, item?.accelerator];
    });
  for (const place of [
    ["projects"],
    ["projects", "session", session],
    ["projects", "project", project, "settings"],
    ["projects", "new-channel"],
    ["terminals"],
    ["agents"],
    ["settings", "keys"],
  ]) {
    await ws.open(...place);
    expect(await choose()).toEqual(["Home", "Shift+Command+H"]);
    await expect.poll(() => hash(page)).toBe("#/home");
    await expect(page.locator(".home-card")).toBeVisible();
  }
  // Also out of the search, which would hide where it went.
  await ws.open("agents");
  await page.keyboard.press("Meta+K");
  const search = page.getByRole("dialog", { name: "Search" });
  await expect(search).toBeVisible();
  await choose();
  await expect.poll(() => hash(page)).toBe("#/home");
  await expect(search).toHaveCount(0);
});

test("channel_settings: who and what comes before how it looks", async ({
  ws,
}) => {
  const { page } = ws;
  const { project } = await ws.talk();
  const { channel_id } = await ws.call("project.get", { id: project });
  await ws.open("projects", "channel", channel_id);
  await expect(main(page).getByRole("heading", { level: 2 })).toHaveText([
    "Agents",
    "Projects",
    "Color and icon",
  ]);
  await expect(main(page)).toContainText("Claude Opus 5.5");
  expect(await violations(page)).toEqual([]);
});

test("page_top: a page opens at its top, also after one that was scrolled", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo } = await ws.onboard();
  const { channel } = await ws.project([margo]);
  await toSize(ws, 860, 600);
  const top = () =>
    page.locator(".screen").evaluate((screen) => screen.scrollTop);
  for (const to of [
    ["projects", "channel", channel],
    ["agents", margo],
    ["agents", "new"],
  ]) {
    await ws.open(...to);
    await expect(heading(page)).toBeInViewport();
    await expect.poll(top).toBe(0);
    await page.locator(".screen").evaluate((it) => it.scrollTo(0, 400));
    await expect.poll(top).toBeGreaterThan(0);
  }
});

test("polish: one way to a session, and nothing about what there is not", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo } = await ws.onboard();
  await addKey(ws, "anthropic");
  const { repo } = await inRepository(ws, true);

  // A new project with nothing to copy and nothing to run.
  await expect(page.getByText("New session", { exact: true })).toHaveCount(1);
  await expect(page.getByText("Start a session")).toHaveCount(0);
  await expect(page.locator(".stops > li")).toHaveCount(1);
  await expect(main(page)).not.toContainText("There is none");
  await button(page, "Hide this").click();
  await expect(page.locator(".stops")).toHaveCount(0);
  await expect(main(page)).toContainText("Separate files and branch");
  await expect(main(page)).not.toContainText("Setup of this repository");

  // With one agent there is nobody else who could take part.
  await ws.call("project.set_agents", { id: repo, agents: [margo] });
  await ws.open("projects", "project", repo, "settings");
  await button(page, "Add agent").click();
  await expect(main(page)).toContainText("There is no other agent yet.");
  await expect(main(page)).not.toContainText("Every agent takes part");

  const { agent } = await ws.call("agent.create", {
    handle: "finch",
    name: "Finch",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  await ws.open("agents", margo);
  await expect(main(page)).toContainText("Delete the personality");
  await ws.open("agents", agent.id);
  await expect(heading(page)).toContainText("Finch");
  await expect(main(page)).not.toContainText("Delete the personality");

  // The same spelling everywhere.
  await ws.open("projects", "new-channel");
  await expect(main(page)).toContainText("color");
  await expect(main(page)).not.toContainText(/colour/i);
  const bar = await page
    .locator("main")
    .evaluate((it) => getComputedStyle(it).scrollbarWidth);
  expect(bar).toBe("thin");
});

// All of it ------------------------------------------------------------------------

/**
 * What it took with a key when this was written. Raise neither without a reason.
 * With a plan it is less: see models-place.spec.ts.
 */
const MOST_SCREENS = 5;
const MOST_ACTIONS = 9;
/** It looks like one, and nobody has it. */
const KEY = ["sk", "ant", "api03", "x".repeat(40)].join("-");

/** What the browser does with Command and V, without the clipboard of this Mac. */
const paste = (field: Locator, text: string) =>
  field.evaluate((field, text) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", text);
    const event = { clipboardData, bubbles: true, cancelable: true };
    field.dispatchEvent(new ClipboardEvent("paste", event));
  }, text);

test("first_answer_path: how far it is from nothing to an answer", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.folderDialog(await checkout(ws, "shop"));
  const screens = new Set<string>();
  let actions = 0;
  const title = async () => (await heading(page).textContent()) ?? "";
  /** One thing that a person does. It counts the screen that they do it on. */
  const act = async (what: Promise<unknown>) => {
    await what;
    actions += 1;
  };
  const on = async (name: string, shows: string | RegExp) => {
    await expect(heading(page)).toHaveText(shows);
    expect(await title()).not.toBe("");
    screens.add(name);
  };
  await on("Home", ASKS);
  await expect(box(page)).toBeFocused();
  await act(page.keyboard.type("Where do we start?"));
  await act(button(page, "Plan this").click());
  await on("New project", "New project");
  // The button, and the folder in the dialog of the system.
  await act(button(page, "Add a repository").click());
  const work = "Where do we start";
  await act(expect(field(page, "Project name")).toHaveValue(work));
  await act(button(page, "Create project").click());
  await on("Models", MODELS);
  await act(button(page, "Add a key").click());
  const key = page.getByLabel("Anthropic key", { exact: true });
  await expect(key).toBeFocused();
  // A key that is pasted is saved, so there is no button to press after it.
  await act(paste(key, KEY));
  await on("Limits", "Limits");
  await act(button(page, "Use these limits").click());
  // What was written is there, with an agent to answer it.
  await on("Home", ASKS);
  await ws.script([{ text: ["With the prices."] }]);
  await act(button(page, "Start").click());
  await ws.begun();
  screens.add("Session");
  await expect(main(page)).toContainText("With the prices.");
  expect(screens.size).toBeLessThanOrEqual(MOST_SCREENS);
  expect(actions).toBeLessThanOrEqual(MOST_ACTIONS);
});

test("first_answer_keys: the same with the keyboard only", async ({ ws }) => {
  const { page } = ws;
  await ws.folderDialog(await checkout(ws, "shop"));
  await expect(heading(page)).toHaveText(ASKS);
  await expect(box(page)).toBeFocused();
  /** Tab until this has the focus, as somebody does who sees where it is. */
  const to = async (what: Locator) => {
    for (let presses = 0; presses < 40; presses++) {
      if (await what.evaluate((it) => it === document.activeElement)) return;
      await page.keyboard.press("Tab");
    }
    await expect(what).toBeFocused();
  };
  const press = async (what: Locator) => {
    await to(what);
    await page.keyboard.press("Enter");
  };
  await page.keyboard.type("Where do we start?");
  await page.keyboard.press("Enter");
  await expect(button(page, "Add a repository")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(field(page, "Project name")).toBeFocused();
  // Return in a field is the button of the form.
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText(MODELS);
  await press(button(page, "Add a key"));
  await expect(page.getByLabel("Anthropic key", { exact: true })).toBeFocused();
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await press(button(page, "Use these limits"));
  await expect(box(page)).toBeFocused();
  await expect(button(page, "Start")).toBeEnabled();
  await ws.script([{ text: ["With the prices."] }]);
  await page.keyboard.press("Enter");
  await ws.begun();
  await expect(main(page)).toContainText("With the prices.");
});

test("first_screens: small windows, large text and other looks", async ({
  ws,
}) => {
  test.slow();
  const { page } = ws;
  await ws.folderDialog(await checkout(ws, "shop"));
  const { project } = await ws.project([], { folder: "other" });
  const { channel_id } = await ws.call("project.get", { id: project });
  const { agent } = await ws.call("agent.create", {
    handle: "margo",
    name: "Margo",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  for (const look of [
    { "look.palette": "paper" },
    { "look.palette": "high_contrast" },
    { "look.palette": "charcoal", "look.size": 22, "look.space": "roomy" },
  ] as const) {
    for (const [key, value] of Object.entries(look))
      await ws.call("settings.set", { key, value } as never);
    const root = page.locator("html");
    await expect(root).toHaveAttribute("data-palette", look["look.palette"]);
    if ("look.size" in look)
      await expect
        .poll(() => root.evaluate((it) => it.style.cssText))
        .toContain(`--text-scale: ${22 / 14}`);
    for (const [width, height] of [
      [1024, 700],
      [860, 600],
    ] as const) {
      await toSize(ws, width, height);
      for (const place of [
        ["home"],
        ["home", "models"],
        ["home", "limits"],
        ["projects", "new-project"],
        ["projects", "new-channel"],
        ["projects", "channel", channel_id],
        ["agents", "new", "projects", "channel", channel_id],
        ["agents", agent.id, "model"],
        ["settings", "keys", "add", "home"],
      ]) {
        await ws.open(...place);
        const where = `${place.join("/")} ${width} ${JSON.stringify(look)}`;
        const wide = () =>
          page.evaluate(() => {
            const it = document.querySelector(".screen") as HTMLElement;
            return it.scrollWidth - it.clientWidth;
          });
        await expect.poll(wide, where).toBeLessThanOrEqual(0);
        expect(await violations(page), where).toEqual([]);
      }
    }
  }
});
