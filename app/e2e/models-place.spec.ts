// Where agents get their models: a plan that the user has, a key, or a proxy of
// their own. One question in setup, the same four in the settings, and what a
// session says while a plan can't be used.
//
// Agents on the Claude plan are answered by the engine, with a script in the place of
// the coding tool. What stands in for ChatGPT is in plans.ts. No test signs in
// anywhere or finds a coding tool that is installed.

import { chmod, mkdir, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import type { ClaudePlanState } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { answers, paidByKey, usedUp, withCredits } from "./claude-tool.ts";
import { sideBySide } from "./desk.ts";
import { NO_TOOL, ON_MAX, Plans, SIGNED_OUT } from "./plans.ts";
import { Installed } from "./stand-ins.ts";
import { screenOf } from "./terminals.ts";
import { come, itemOn } from "./waiting.ts";
import {
  checkout,
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const main = (page: Page) => page.getByRole("main");
const heading = (page: Page) => page.locator("main h1");
const link = (page: Page, name: string | RegExp) =>
  main(page).getByRole("link", { name });
const button = (page: Page, name: string | RegExp) =>
  main(page).getByRole("button", { name });
const place = (page: Page, id: string) => page.locator(`[data-place="${id}"]`);
/** What was found there. What isn't well with it has a line of its own. */
const found = (page: Page, id: string) =>
  place(page, id).locator(".place-found:not([data-but])");
const but = (page: Page, id: string) =>
  place(page, id).locator(".place-found[data-but]");
const box = (page: Page) => page.locator(".home-card textarea");
const field = (page: Page) => page.locator("textarea").last();
const bar = (page: Page) => page.locator('[data-bar="question"]');
/** Below the field: who pays for what is sent there. */
const paying = (page: Page) => page.locator(".using-plan");
const footer = (page: Page) => page.locator("footer .today");

const NAMES = [
  "Your Claude plan",
  "Your ChatGPT plan",
  "An API key",
  "LiteLLM",
];

/** A name that somebody wrote stands apart from the sentence around it. */
const MARGO = "\u2068Margo\u2069";
const SIGNED_OUT_SAYS = `${MARGO} can't answer until you sign in.`;

/** What only happens after a click of the user. */
const BY_CLICK = [
  "claude_plan.set_enabled",
  "terminal.spawn",
  "chatgpt.sign_in_notice",
  "secrets.set",
  "settings.set",
  "limits.set_plan",
  "agent.create",
];
const clicked = async (plans: Plans) =>
  (await plans.asked()).filter((method) => BY_CLICK.includes(method));

const providerOf = async (ws: Workspace, id: string) =>
  (await ws.call("agent.get", { id })).agent.provider;

/** Whether agents may use the Claude plan. It begins as off. */
const inUse = async (ws: Workspace) => {
  const key = "providers.claude_plan.enabled";
  return (await ws.call("settings.get", { keys: [key] }))[key];
};

/** The user is back from another program, where something has changed. */
async function changed(ws: Workspace, plans: Plans, state: ClaudePlanState) {
  await plans.claude(state);
  // Coming back twice at once is one question.
  await ws.page.waitForTimeout(1_050);
  await plans.back();
}

/** Margo answers on that plan, in a session where a key has paid before. */
async function onPlan(ws: Workspace) {
  const talk = await ws.answered();
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await plans.use("claude_plan");
  await ws.call("agent.update", {
    id: talk.margo,
    provider: "claude_plan",
    model: "claude-opus-5-5",
  });
  return { ...talk, plans };
}

/** Say something in the session that is open. */
async function send(page: Page, text: string) {
  await field(page).fill(text);
  await page.keyboard.press("Enter");
}

/** Say something there, which the engine holds back for this reason. */
async function held(ws: Workspace, session: string, code: string) {
  await ws.open("projects", "session", session);
  await send(ws.page, "And then?");
  await expect(bar(ws.page)).toHaveAttribute("data-code", code);
}

/** In three hours, in whole seconds as the tool has it. */
const later = () => (Math.floor(Date.now() / 1_000) + 3 * 3_600) * 1_000;

/** Everything that a screen reader is told from now on. */
const listen = (page: Page) =>
  page.evaluate(() => {
    const heard: string[] = [];
    Object.assign(window, { heard });
    const line = document.querySelector("p.unseen[role=status]") as Element;
    new MutationObserver((all) => {
      for (const { addedNodes } of all)
        for (const node of addedNodes) heard.push(node.textContent ?? "");
    }).observe(line, { childList: true });
  });
const heard = (page: Page) =>
  page.evaluate(() => (window as unknown as { heard: string[] }).heard);

// In setup -------------------------------------------------------------------------

test("models_place_first_run: with a plan it is one click, and no key, amount or model to type", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await ws.folderDialog(await checkout(ws, "shop"));
  let actions = 0;
  const act = async (what: Promise<unknown>) => {
    await what;
    actions += 1;
  };
  await expect(heading(page)).toHaveText(/Four steps/);
  await expect(page.locator('[data-step="model"]')).toContainText(
    "Your Claude or ChatGPT plan, an API key, or a LiteLLM of your own.",
  );
  await act(link(page, "Choose models").click());
  await expect(heading(page)).toHaveText(
    "Where do your agents get their models?",
  );
  await expect(page.locator(".places h2")).toHaveText(NAMES);
  await expect(found(page, "claude_plan")).toHaveText(
    "Claude Code is signed in with your Max plan.",
  );
  // Looking at it chooses nothing.
  expect(await clicked(plans)).toEqual([]);
  const use = button(page, "Use it");
  await expect(use).toHaveCount(1);
  await expect(page.locator(".places .button-main")).toHaveText(["Use it"]);
  await act(use.click());

  // Straight on, and nothing about money.
  await expect(heading(page)).toHaveText("Limits");
  await expect(main(page)).toContainText("2 of 4");
  await expect(main(page)).not.toContainText("$");
  await expect(main(page)).toContainText(
    "Goober sees that only when the first of these replies has begun. That one runs to its end, and then Goober asks you.",
  );
  await act(button(page, "Use these limits").click());
  await expect(heading(page)).toHaveText("New project");
  await act(button(page, "Add a repository").click());
  actions += 1; // The folder, in the dialog of the system.
  await act(button(page, "Create project").click());

  // A name and the plan's usual model are there.
  await expect(heading(page)).toHaveText("New agent");
  const group = page.locator('.model-group[data-provider="claude_plan"]');
  await expect(group.locator("legend")).toHaveText(/^Your Claude plan/);
  await expect(group.getByRole("radio", { checked: true })).toHaveCount(1);
  await expect(page.locator(".model-group .code")).toHaveCount(0);
  await act(page.keyboard.press("Enter"));
  await expect(box(page)).toBeFocused();
  await plans.tool.reply("With the prices.");
  await page.keyboard.type("Where do we start?");
  await act(page.keyboard.press("Enter"));
  await ws.begun();
  await expect(main(page)).toContainText("With the prices.");
  // With the message itself, which is the one field, it is one more.
  expect(actions + 1).toBeLessThanOrEqual(10);

  await expect(main(page)).toContainText("Using your Claude plan.");
  await expect(main(page)).toContainText("On your plan");
  await expect(footer(page)).toHaveText("Today1 of 300 requests");
  expect(await inUse(ws)).toBe(true);
  const [agent] = (await ws.call("agent.list", {})).items;
  expect(agent?.provider).toBe("claude_plan");
  expect(await ws.requests()).toEqual([]);
});

test("models_place_keys: the same with the keyboard only", async ({ ws }) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await ws.folderDialog(await checkout(ws, "shop"));
  await expect(heading(page)).toHaveText(/Four steps/);
  const press = async (what: Locator) => {
    for (let presses = 0; presses < 40; presses++) {
      if (await what.evaluate((it) => it === document.activeElement)) break;
      await page.keyboard.press("Tab");
    }
    await expect(what).toBeFocused();
    await page.keyboard.press("Enter");
  };
  await press(link(page, "Choose models"));
  await expect(found(page, "claude_plan")).toContainText("Max plan");
  await press(button(page, "Use it"));
  await press(button(page, "Use these limits"));
  await press(button(page, "Add a repository"));
  await expect(page.getByLabel("Project name", { exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Name", { exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(box(page)).toBeFocused();
  await plans.tool.reply("With the prices.");
  await page.keyboard.type("Where do we start?");
  await page.keyboard.press("Enter");
  await ws.begun();
  await expect(main(page)).toContainText("With the prices.");
});

test("found_and_said: each state has its line and its way out", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober);
  await ws.open("home", "models");
  const states: [ClaudePlanState, said: string | RegExp, way: string][] = [
    [NO_TOOL, "Claude Code isn't on this Mac.", "How to get it"],
    [
      { ...SIGNED_OUT, tool: "too_old", version: "2.0.1", sign_in: null },
      "Claude Code is too old for this.",
      "How to update it",
    ],
    [
      { ...SIGNED_OUT, tool: "not_original", sign_in: null },
      /isn't signed by Anthropic/,
      "How to install it",
    ],
    [
      { ...SIGNED_OUT, tool: "not_safe", sign_in: null },
      /Somebody else on this Mac can change/,
      "How to install it",
    ],
    [
      { ...SIGNED_OUT, tool: "silent", sign_in: null },
      /can't tell whether/,
      "Look again",
    ],
    [SIGNED_OUT, "Claude Code isn't signed in.", "Sign in"],
    [
      { ...SIGNED_OUT, sign_in: "key" },
      "Claude Code pays with an API key now, not with a plan.",
      "Sign in with a plan",
    ],
    [ON_MAX, "Claude Code is signed in with your Max plan.", "Use it"],
    [
      { ...ON_MAX, plan: null },
      "Claude Code is signed in with your plan.",
      "Use it",
    ],
  ];
  for (const [state, said, way] of states) {
    await changed(ws, plans, state);
    await expect(found(page, "claude_plan")).toHaveText(said);
    await expect(
      place(page, "claude_plan").locator(".place-end .button"),
    ).toHaveText(way);
  }
  // Two keys are named, and count as chosen.
  for (const provider of ["anthropic", "openai"] as const)
    await ws.call("secrets.set", { provider, key: "x" });
  await page.reload();
  await expect(found(page, "keys")).toHaveText(
    "Your Anthropic and OpenAI keys are in the Mac Keychain.",
  );
  expect(await clicked(plans)).toEqual([]);
});

/** A program that asks one thing, as the sign-in of the tool does. */
async function signInProgram(installed: Installed, code = 0): Promise<void> {
  const at = installed.place("claude");
  await mkdir(dirname(at), { recursive: true });
  await writeFile(
    at,
    `#!/bin/sh\necho "asked for: $*"\necho "Say yes in your browser"\nread answer\nexit ${code}\n`,
  );
  await chmod(at, 0o755);
}

test("not_signed_in: the tool's own sign-in, in a terminal below the row", async ({
  ws,
}) => {
  const { page } = ws;
  const installed = new Installed(ws);
  await installed.shell("");
  await signInProgram(installed);
  const plans = await Plans.begin(ws.goober, SIGNED_OUT);
  await ws.open("home", "models");
  const mine = place(page, "claude_plan");
  const screen = mine.locator(".terminal-pane");
  const shows = (text: string) =>
    expect.poll(() => screenOf(screen)).toContain(text);
  // One that was closed stays in the list, and has no screen any more.
  const running = async () =>
    (await ws.call("terminal.list", {})).items.filter(({ screen }) => screen)
      .length;
  expect(await running()).toBe(0);
  await button(page, "Sign in").click();
  await shows("asked for: auth login");
  await expect(mine).toContainText("Claude Code asks you itself");
  await expect(main(page)).not.toContainText(/sign in with (your )?Claude/i);
  expect(await violations(page)).toEqual([]);

  // Changing one's mind ends what runs there.
  await button(page, "Cancel").click();
  await expect(screen).toHaveCount(0);
  await expect(button(page, "Sign in")).toBeFocused();
  await expect.poll(running).toBe(0);

  // One that ended well and changed nothing.
  await button(page, "Sign in").click();
  await shows("Say yes in your browser");
  await page.keyboard.type("yes\n");
  await expect(mine).toContainText(
    "Claude Code is done, and Goober still finds no plan.",
  );
  await expect(button(page, "Sign in again")).toBeVisible();

  // One that worked: the terminal goes, and Return is all that is left.
  await button(page, "Sign in again").click();
  // Until the new terminal is there, the old one is.
  await expect(button(page, "Sign in again")).toHaveCount(0);
  await shows("Say yes in your browser");
  await plans.claude(ON_MAX);
  await page.keyboard.type("yes\n");
  await expect(found(page, "claude_plan")).toHaveText(
    "Claude Code is signed in with your Max plan.",
  );
  await expect(screen).toHaveCount(0);
  await expect(button(page, "Use it")).toBeFocused();
  await expect.poll(running).toBe(0);
  expect(await inUse(ws)).toBe(false);
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Limits");
});

test("plan_and_key: the plan comes first, and each has limits of its own", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await Plans.begin(ws.goober, ON_MAX);
  await ws.open("home", "models");
  await place(page, "claude_plan").getByRole("button").click();
  await expect(page.locator(".limits h2")).toHaveText([
    "On a plan",
    "With a key",
  ]);
  const sentences = page.locator(".limits .card");
  await expect(sentences).toHaveText([
    /Ask me after\s*requests for one message/,
    /Stop after\s*requests a day/,
    /Ask me after\s*\$\s*for one message/,
    /Stop after\s*\$\s*a day/,
  ]);
  await button(page, "Use these limits").click();
  await expect(heading(page)).toHaveText("New project");
  expect(await ws.call("limits.get", {})).toEqual({
    burst_ask: { micro_usd: 2_000_000 },
    daily_stop: { micro_usd: 10_000_000 },
  });
  await ws.open("agents", "new");
  const groups = page.locator(".model-group[data-provider] .model-place");
  await expect(groups).toHaveText(["Your Claude plan", /Anthropic key/]);
  const chosen = main(page).getByRole("radio", { checked: true });
  await expect(chosen).toHaveCount(1);
  await expect(
    page
      .locator('.model-group[data-provider="claude_plan"]')
      .getByRole("radio", { checked: true }),
  ).toHaveCount(1);
});

test("only_a_plan: somebody without a key is told nothing about keys or dollars", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await plans.use("claude_plan");
  const { agent: margo } = await ws.call("agent.create", {
    handle: "margo",
    name: "Margo",
    provider: "claude_plan",
    model: "sonnet",
  });
  const { project } = await ws.project([margo.id]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  await plans.tool.reply("Yes.");
  await ws.call("session.send_message", { session_id: session, text: "Hm?" });
  await ws.quiet(session);
  const silent = async (...at: string[]) => {
    await ws.open(...at);
    await expect(page.locator("footer")).toContainText("of 300 requests");
    for (const part of [main(page), page.locator("footer")])
      await expect(part, at.join("/")).not.toContainText(
        /\$|dollar|has cost|spend|\bkeys? (for|yet)|a key|API key/i,
      );
  };
  await silent("home");
  await silent("projects", "session", session);
  await silent("projects", "project", project, "page");
  await silent("agents", margo.id);
  await silent("agents", margo.id, "model");
  await silent("agents", "new");
  await silent("settings", "limits");
  await expect(page.locator(".limits")).toHaveCount(1);
  const unseen = "Goober can't see what these replies cost";
  await expect(main(page)).toContainText(`${unseen}.`);
  await silent("settings", "notifications");
  // Whoever looks for the other limits finds them, and what they don't stop.
  await ws.open("settings", "limits", "limits.daily_stop");
  await expect(page.locator(".limits")).toHaveCount(2);
  await expect(main(page)).toContainText(
    `${unseen}, so no limit in dollars counts them.`,
  );

  await plans.claude(SIGNED_OUT);
  await held(ws, session, "plan_signed_out");
  await silent("projects", "session", session);
  await silent("home");
  // What began to wait while the page was opening is behind a button.
  const show = button(page, "Show it");
  await expect(show.or(main(page).getByText(SIGNED_OUT_SAYS))).toBeVisible();
  if (await show.isVisible()) await show.click();
  await expect(main(page)).toContainText(SIGNED_OUT_SAYS);
  await silent("home");
  await expect(link(page, "Models and keys")).toHaveCount(0);

  // A list with nothing but used up models would be no way out. The tool can't say
  // until when, so nobody is told a time.
  await ws.open("projects", "session", session);
  await expect(bar(page)).toBeVisible();
  await changed(ws, plans, ON_MAX);
  await expect(bar(page)).toContainText(`${MARGO} can answer now.`);
  await plans.tool.reply(usedUp());
  await bar(page).getByRole("button", { name: "Try again" }).click();
  await expect(bar(page)).toContainText("Your Claude plan is used up for now.");
  await expect(bar(page)).toContainText(
    "You can wait, or add another way to get models.",
  );
  await expect(link(page, "Choose another model")).toHaveCount(0);
  await bar(page).getByRole("link", { name: "Open Models and keys" }).click();
  await expect(heading(page)).toHaveText("Models and keys");
  await expect(link(page, /^Back to .*Payment step/)).toBeVisible();
});

test("both_plans: who answers on which is said before the first message", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await plans.use("claude_plan");
  await plans.use("chatgpt");
  for (const [name, provider] of [
    ["Margo", "claude_plan"],
    ["Finch", "chatgpt"],
  ] as const) {
    await ws.open("agents", "new");
    const group = page.locator(`.model-group[data-provider="${provider}"]`);
    await group.getByRole("radio").first().check();
    await page.getByLabel("Name", { exact: true }).fill(name);
    await page.keyboard.press("Enter");
    await expect(heading(page)).toHaveText(name);
  }
  const all = (await ws.call("agent.list", {})).items;
  expect(all).toHaveLength(2);
  const { project } = await ws.project(all.map(({ id }) => id));
  await ws.open("home");
  const start = page.locator(".home-card");
  await expect(start).toContainText(`Using your Claude plan for ${MARGO}.`);
  await expect(start).toContainText(
    "Using your ChatGPT plan for \u2068Finch\u2069.",
  );
  // Whoever doesn't take part isn't in it, and nobody has to be told apart then.
  await start.getByRole("button", { name: "Finch" }).click();
  await expect(start).toContainText("Using your Claude plan.");
  await expect(start).not.toContainText("ChatGPT");
  await expect(start.getByRole("link", { name: /usage/ })).toHaveCount(0);

  // A new session of the project takes both, and says so as well.
  await ws.open("projects", "project", project, "new");
  const session = page.locator(".new-session");
  await expect(session).toContainText(`Using your Claude plan for ${MARGO}.`);
  await expect(session).toContainText(
    "Using your ChatGPT plan for \u2068Finch\u2069.",
  );
  await expect(session.getByRole("link", { name: /usage/ })).toHaveCount(0);
});

// In the settings -------------------------------------------------------------------

test("settings_has_the_same_four: with the same words, and a way out of each", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo } = await onPlan(ws);
  const lines = async () => {
    await expect(found(page, "claude_plan")).toContainText("Max plan");
    return page
      .locator(".places .place")
      .evaluateAll((rows) =>
        rows.map((row) => [
          row.querySelector("h2")?.textContent,
          row.querySelector(".place-about .note")?.textContent,
        ]),
      );
  };
  await ws.open("home", "models");
  const inSetup = await lines();
  await ws.open("settings", "keys");
  expect(await lines()).toEqual(inSetup);
  expect(inSetup.map(([name]) => name)).toEqual(NAMES);

  const mine = place(page, "claude_plan");
  await expect(mine).toContainText("In use");
  await expect(mine).toContainText(`${MARGO} uses this`);
  await expect(mine).toContainText("Goober asks Claude Code to keep no");
  await expect(mine.getByRole("button", { name: "Sign out" })).toHaveCount(0);
  await mine.getByRole("button", { name: "Stop using it" }).click();
  await expect(mine.getByRole("button", { name: "Use it" })).toBeFocused();
  expect(await inUse(ws)).toBe(false);

  // Whoever has it says that they can't answer, and nothing about a price.
  await ws.open("agents", margo);
  await expect(main(page)).toContainText(
    `You don't use that plan here now. So ${MARGO} can't answer.`,
  );
  await expect(main(page)).toContainText(`${MARGO} can't read files yet.`);
  await expect(main(page)).not.toContainText("$");
  await expect(main(page).getByText(/price/i)).toHaveCount(0);

  await page.getByRole("button", { name: "Undo" }).click();
  // The page shows it at once, and the engine has it a moment later.
  await expect(main(page)).not.toContainText("can't answer");
  await expect.poll(() => inUse(ws)).toBe(true);
});

test("picker_groups_by_place: with who pays, and one that is closed says why", async ({
  ws,
}) => {
  const { page } = ws;
  const { plans } = await onPlan(ws);
  await plans.use("chatgpt");
  await ws.open("agents", "new");
  const places = page.locator(".model-group[data-provider]");
  await expect(places.locator(".model-place")).toHaveText([
    "Your Claude plan",
    "Your ChatGPT plan",
    "Your Anthropic key",
    "Your Fireworks key",
  ]);
  const mine = page.locator('.model-group[data-provider="claude_plan"]');
  await expect(mine).toContainText("Replies count toward its limits.");
  await changed(ws, plans, SIGNED_OUT);
  await expect(mine).toContainText("Claude Code isn't signed in.");
  await expect(mine).toHaveAttribute("data-closed");
  await expect(mine.getByRole("radio")).toHaveCount(0);
  await mine.getByRole("link", { name: "Open Models and keys" }).click();
  await expect(heading(page)).toHaveText("Models and keys");
  await expect(place(page, "claude_plan")).toBeInViewport();
});

test("no_key_way_out_offers_a_plan: one click, the same model, and back again", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo, session } = await ws.answered();
  await ws.call("secrets.delete", { provider: "anthropic" });
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await ws.open("projects", "session", session);
  await field(page).fill("And then?");
  await page.keyboard.press("Enter");
  await expect(bar(page)).toHaveAttribute("data-code", "no_key");
  // Not in use yet, so the key comes first.
  const ways = bar(page).locator(".buttons > .button");
  await expect(ways.first()).toHaveText(/key/i);
  const instead = bar(page).getByRole("button", {
    name: "Use your Claude plan instead",
  });
  await instead.click();
  await expect.poll(() => providerOf(ws, margo)).toBe("claude_plan");
  const said = page.locator(".toast");
  await expect(said).toContainText(
    `${MARGO} answers with your Claude plan now, and not with a key for Anthropic. The model is the same.`,
  );
  await said.getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => providerOf(ws, margo)).toBe("anthropic");
  await expect.poll(() => inUse(ws)).toBe(false);

  // With the plan in use it is the first way.
  await plans.use("claude_plan");
  await expect(ways.first()).toHaveText("Use your Claude plan instead");
});

// In a session ---------------------------------------------------------------------

test("session_label: who answers on a plan, and who has a key", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo, session } = await ws.answered();
  await new Installed(ws).shell("");
  await ws.open("projects", "session", session);
  await expect(field(page)).toBeVisible();
  await expect(main(page)).not.toContainText("Using your");
  await expect(link(page, /^Manage usage/)).toHaveCount(0);

  const plans = await Plans.begin(ws.goober, ON_MAX);
  await plans.use("claude_plan");
  await ws.call("agent.update", { id: margo, provider: "claude_plan" });
  await expect(main(page)).toContainText(
    `Using your Claude plan for ${MARGO}.`,
  );
  await expect(link(page, "Manage usage of your Claude plan")).toHaveAttribute(
    "href",
    "https://claude.ai/settings/usage",
  );
  // Said once, and not again after that.
  const note = page.locator('[data-bar="cant-read"]');
  await expect(note).toContainText(`${MARGO} can't read files yet.`);
  await note.getByRole("button", { name: "Got it" }).click();
  await expect(note).toHaveCount(0);
  await ws.open("home");
  await ws.open("projects", "session", session);
  await expect(field(page)).toBeVisible();
  await expect(note).toHaveCount(0);
});

test("plan_question: signing in elsewhere is seen, said once, and not looked for while hidden", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, plans } = await onPlan(ws);
  await plans.claude(SIGNED_OUT);
  await held(ws, session, "plan_signed_out");
  await expect(bar(page)).toContainText(SIGNED_OUT_SAYS);
  const looks = () => plans.times("claude_plan.state");
  await expect.poll(looks).toBeGreaterThan(0);

  const show = (state: string) =>
    page.evaluate((state) => {
      Object.defineProperty(document, "visibilityState", {
        configurable: true,
        get: () => state,
      });
      document.dispatchEvent(new Event("visibilitychange"));
    }, state);
  await listen(page);
  await show("hidden");
  const before = await looks();
  await changed(ws, plans, ON_MAX);
  await page.waitForTimeout(1_500);
  expect(await looks()).toBe(before);
  await expect(bar(page)).toContainText(SIGNED_OUT_SAYS);

  await show("visible");
  await expect(bar(page)).toContainText(`${MARGO} can answer now.`);
  await page.waitForTimeout(500);
  await changed(ws, plans, ON_MAX);
  await expect.poll(looks).toBeGreaterThan(before + 1);
  const said = (await heard(page)).filter((it) =>
    it.includes("can answer now"),
  );
  expect(said).toHaveLength(1);
  // Nothing is sent before the user says so.
  await plans.tool.reply("Then the tax.");
  const again = bar(page).locator(".button").first();
  await expect(again).toHaveText("Try again");
  await expect(main(page)).not.toContainText("Then the tax.");
  await again.click();
  await expect(main(page)).toContainText("Then the tax.");
  await expect(bar(page)).toHaveCount(0);
});

test("plan_question: from the session to the sign-in, and back to it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, plans } = await onPlan(ws);
  await plans.claude(SIGNED_OUT);
  await held(ws, session, "plan_signed_out");
  await bar(page).getByRole("link", { name: "Sign in" }).click();
  await expect(place(page, "claude_plan")).toBeInViewport();
  await expect(found(page, "claude_plan")).toContainText("isn't signed in");
  await changed(ws, plans, ON_MAX);
  const back = link(page, /^Back to .*Payment step/).last();
  await expect(back).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(bar(page)).toContainText(`${MARGO} can answer now.`);
});

test("plan_got_it: after a notice is closed, the keyboard is in the field", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project } = await onPlan(ws);
  const notice = page.locator('[data-bar="cant-read"]');
  const gotIt = notice.getByRole("button", { name: "Got it" });
  /** Each session says it once. */
  const begin = async (id: string) => {
    await ws.open("projects", "session", id);
    await expect(notice).toContainText("can't read files yet");
    await expect(field(page)).toBeFocused();
  };
  const another = async (title: string) =>
    (await ws.call("session.create", { project_id: project, title })).id;
  /** Nobody clicks into it, and what is typed next arrives. */
  const goesOn = async (text: string) => {
    await expect(notice).toHaveCount(0);
    await expect(field(page)).toBeFocused();
    await page.keyboard.type(text);
    await expect(field(page)).toHaveValue(text);
  };
  await begin(session);
  await gotIt.click();
  await goesOn("With the mouse.");

  await begin(await another("With keys only"));
  await page.keyboard.press("Shift+Tab");
  await expect(gotIt).toBeFocused();
  await page.keyboard.press("Enter");
  await goesOn("With Return.");

  await begin(await another("With Escape"));
  await page.keyboard.press("Shift+Tab");
  await expect(gotIt).toBeFocused();
  await page.keyboard.press("Escape");
  await goesOn("With Escape.");
});

test("plan_used_up: until when, two ways, and never a key by itself", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo, session, plans } = await onPlan(ws);
  const at = later();
  // There is a key as well, which could answer.
  const before = (await ws.requests()).length;
  await plans.tool.reply(usedUp(at));
  await held(ws, session, "plan_used_up");
  const clock = await page.evaluate(
    (at) =>
      new Date(at).toLocaleTimeString("en-US", {
        hour: "numeric",
        minute: "2-digit",
      }),
    at,
  );
  // In three hours it can be tomorrow.
  const until = `used up until (tomorrow at )?${clock}\\.`;
  await expect(bar(page)).toContainText(new RegExp(until));
  await expect(
    bar(page).getByRole("link", { name: "Choose another model" }),
  ).toBeVisible();
  // Nothing came, so nobody has to wonder what that cost.
  const refused = page.locator("article", {
    has: page.locator('.end[data-end="plan_used_up"]'),
  });
  await expect(refused).toContainText("could not answer");
  await expect(refused.locator(".message-cost")).toHaveCount(0);
  await expect(footer(page)).toContainText("1 of 300 requests");
  await expect(footer(page)).not.toContainText(/unknown|and more/);
  // Below the field it says the same, also once nobody asks any more.
  const says = new RegExp(`^Your Claude plan is ${until}`);
  await expect(paying(page)).toHaveText(says);
  await expect(main(page)).not.toContainText("Using your Claude plan");
  await bar(page).getByRole("button", { name: "Stop" }).click();
  await expect(bar(page)).toHaveCount(0);
  await expect(field(page)).toBeFocused();
  await expect(paying(page)).toHaveText(says);
  await ws.open("home");
  await expect(paying(page)).toHaveText(says);

  // The check mark is beside what is well, and only there.
  await ws.open("settings", "keys");
  await expect(found(page, "claude_plan")).toHaveText(
    "Claude Code is signed in with your Max plan.",
  );
  await expect(but(page, "claude_plan")).toHaveText(
    new RegExp(`^It is ${until}$`),
  );
  const mark = (line: Locator) => line.locator("svg").innerHTML();
  expect(await mark(found(page, "claude_plan"))).not.toBe(
    await mark(but(page, "claude_plan")),
  );
  await expect(place(page, "claude_plan").getByRole("status")).toHaveCount(1);
  expect(await providerOf(ws, margo)).toBe("claude_plan");
  expect(await ws.requests()).toHaveLength(before);
});

test("plan_limits_question: both limits count requests, and say no amount", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, finch, plans } = await onPlan(ws);
  await ws.call("agent.update", {
    id: finch,
    provider: "claude_plan",
    model: "claude-opus-5-5",
  });
  await ws.call("limits.set_plan", {
    burst_ask: { requests: 1 },
    daily_stop: { requests: 2 },
  });
  await plans.tool.reply("Then the tax.");
  await ws.open("projects", "session", session);
  await send(page, "@margo @finch what comes first?");
  await expect(bar(page)).toHaveAttribute("data-code", "plan_ask_to_continue");
  await expect(main(page)).toContainText("Then the tax.");
  await expect(bar(page)).toContainText("Up to 1 more request to your plan.");
  await expect(bar(page)).toContainText(
    "Your message has taken 1 request so far.",
  );
  await expect(bar(page)).not.toContainText("$");
  await plans.tool.reply("Then the total.");
  await bar(page).getByRole("button", { name: "Continue" }).click();
  await expect(main(page)).toContainText("Then the total.");
  await ws.quiet(session);

  await held(ws, session, "plan_daily_stop");
  await expect(bar(page)).toContainText(
    "Your plans have had 2 of 2 requests today.",
  );
  await expect(bar(page)).not.toContainText("$");
  await bar(page).getByRole("link", { name: "Open limits" }).click();
  const day = page.getByRole("textbox", { name: /^Stop after, requests/ });
  await day.fill("300");
  await day.press("Enter");
  await expect(day).toHaveValue("300");
  await ws.open("projects", "session", session);
  await plans.tool.reply("Nothing.");
  await bar(page).getByRole("button", { name: "Try again" }).click();
  await expect(main(page)).toContainText("Nothing.");
});

test("plan_usage_credits: each session asks, and only a click there is a yes", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project, plans } = await onPlan(ws);
  const another = (title: string) =>
    ws.call("session.create", { project_id: project, title });
  const [asked, later_on] = [await another("Refunds"), await another("Taxes")];
  // The first reply that they pay for is there before anybody can be asked.
  await plans.tool.reply(answers("Then the tax.", withCredits(later())));
  await ws.open("projects", "session", session);
  await send(page, "What comes first?");
  await expect(main(page)).toContainText("Then the tax.");
  await ws.quiet(session);
  await held(ws, asked.id, "plan_usage_credits");
  await held(ws, session, "plan_usage_credits");
  await expect(bar(page)).toContainText("They cost money.");
  await expect(bar(page)).toContainText(
    "A yes is for this session only, until then. Goober can't see what these replies cost, so no limit in dollars counts them.",
  );
  expect(await plans.times("burst.continue")).toBe(0);

  // It comes while somebody writes the next thing. The keyboard stays there, and
  // Return is for what they write: it waits its turn, and isn't a yes.
  await expect(field(page)).toBeFocused();
  await page.keyboard.type("And who pays?");
  await page.keyboard.press("Enter");
  await expect(page.locator("[data-queued]")).toContainText("And who pays?");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("");
  await page.keyboard.press("Enter");
  await expect(bar(page)).toBeVisible();
  expect(await plans.times("burst.continue")).toBe(0);
  await page
    .locator("[data-queued]")
    .getByRole("button", { name: /Take/ })
    .click();
  await expect(page.locator("[data-queued]")).toHaveCount(0);
  await expect(paying(page)).toContainText("Your Claude plan is used up until");

  // The page that was open last is kept a moment later, so it isn't compared.
  const kept = async () => ({
    ...(await ws.call("settings.get", {})),
    "ui.last_place": undefined,
  });
  const settings = await kept();
  await plans.tool.reply(answers("Then the total.", withCredits(later())));
  await bar(page).getByRole("button", { name: "Use credits" }).click();
  await expect(main(page)).toContainText("Then the total.");
  await expect(bar(page)).toHaveCount(0);
  await expect(field(page)).toBeFocused();
  // Finch has a key, so it is only about Margo.
  const onCredits = `Using usage credits for ${MARGO}.`;
  await expect(paying(page)).toContainText(onCredits);
  expect(await plans.times("burst.continue")).toBe(1);
  // Nobody says what they cost, and the plan's own limits count them all the same.
  await ws.quiet(session);
  const costs = page.locator(".session-body > .talk .message-cost");
  await expect(costs.last()).toHaveText("Cost unknown");
  await expect(page.locator(".session-cost")).toHaveAttribute(
    "title",
    /Goober can't see what 2 replies cost, so there is more$/,
  );
  await expect(footer(page)).toContainText(
    /Today2 of 300 requests\$.* and more of \$/,
  );
  // It is in no setting.
  expect(await kept()).toEqual(settings);

  // Here nobody is asked again. Where it was asked before it still is, and where
  // it wasn't it is now. A reply that says nothing about credits changes nothing.
  await plans.tool.reply("Nothing.");
  await send(page, "And after that?");
  await expect(main(page)).toContainText("Nothing.");
  await expect(paying(page)).toContainText(onCredits);
  await ws.open("projects", "session", asked.id);
  await expect(bar(page)).toHaveAttribute("data-code", "plan_usage_credits");
  await expect(paying(page)).toContainText("Your Claude plan is used up until");
  await held(ws, later_on.id, "plan_usage_credits");
  expect(await plans.times("burst.continue")).toBe(1);
  await ws.open("settings", "keys");
  await expect(but(page, "claude_plan")).toContainText(
    "Sessions in which you said yes use your usage credits.",
  );
});

test("plan_credits_known: the engine says where the user said yes, also after the app was closed", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project, plans } = await onPlan(ws);
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "Refunds",
  });
  await plans.tool.reply(answers("Then the tax.", withCredits(later())));
  await ws.open("projects", "session", session);
  await send(page, "What comes first?");
  await expect(main(page)).toContainText("Then the tax.");
  await ws.quiet(session);
  await held(ws, session, "plan_usage_credits");
  await plans.tool.reply(answers("Then the total.", withCredits(later())));
  await bar(page).getByRole("button", { name: "Use credits" }).click();
  await expect(main(page)).toContainText("Then the total.");
  await ws.quiet(session);
  const onCredits = `Using usage credits for ${MARGO}.`;
  await expect(paying(page)).toContainText(onCredits);

  // The page remembers nothing of it, and it is about money.
  await page.reload();
  await expect(paying(page)).toContainText(onCredits);
  await ws.goober.close();
  await ws.launch();
  await ws.open("projects", "session", session);
  await expect(paying(ws.page)).toContainText(onCredits);
  await held(ws, other, "plan_usage_credits");
  await expect(paying(ws.page)).not.toContainText("usage credits");

  // What the inbox says of it is what it waits for.
  await come(ws.page);
  await expect(itemOn(ws.page)).toContainText(
    `${MARGO} waits for your answer about usage credits.`,
  );
  await expect(main(ws.page)).not.toContainText("have stopped until it is");

  // A yes ends with the engine, and so does what the page says of it.
  await ws.restart();
  await ws.open("projects", "session", session);
  await expect(field(ws.page)).toBeVisible();
  await expect(main(ws.page)).toContainText("Then the total.");
  await expect(main(ws.page)).not.toContainText("Using usage credits");
});

test("plan_credits_draft: a draft says where a yes can be given, and goes by it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, plans } = await onPlan(ws);
  const at_message_id = (await ws.quiet(session)).messages.at(-1)?.id ?? "";
  const { id: thread_id } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id,
    title: "Refunds",
  });
  await plans.tool.reply(answers("Then the tax.", withCredits(later())));
  await ws.call("session.send_message", {
    session_id: session,
    thread_id,
    text: "What comes first?",
  });
  await ws.quiet(session, thread_id);
  await toSize(ws, 1024, 700);
  await sideBySide(ws, session, thread_id);
  const thread = page.locator(".thread");
  const form = page.locator(".ending");
  const bringBack = thread.getByRole("button", { name: "Bring it back" });
  const write = form.getByRole("button", { name: /^Let .*Margo.* write it/ });
  await bringBack.click();
  await write.click();
  const refused = form.getByRole("alert");
  await expect(refused).toHaveText(
    `Your plan is used up, so nothing was sent. Send ${MARGO} a message in this session to use your usage credits, which cost money, or write it yourself.`,
  );
  // All of it can be read, though the buttons stay in sight.
  const notYet = form.getByRole("button", { name: "Not yet" });
  const [end, top] = [await refused.boundingBox(), await notYet.boundingBox()];
  expect((end?.y ?? 0) + (end?.height ?? 0)).toBeLessThan(top?.y ?? 0);
  await notYet.click();
  // The keyboard goes back to where it came from, and Enter would press that.
  await expect(bringBack).toBeFocused();

  await thread.locator("textarea").fill("And then?");
  await page.keyboard.press("Enter");
  await plans.tool.reply("Then the total.");
  await thread.getByRole("button", { name: "Use credits" }).click();
  await expect(thread).toContainText("Then the total.");
  await bringBack.click();
  await plans.tool.reply("They pay the tax first.");
  await write.click();
  await expect(form.locator("textarea")).toHaveValue("They pay the tax first.");

  // It was for the session, and the thread is a part of that.
  await plans.tool.reply("Yes, first.");
  const mainLine = page.locator(".session-body > .talk");
  await mainLine.locator("textarea").fill("The tax?");
  await page.keyboard.press("Enter");
  await expect(mainLine).toContainText("Yes, first.");
  expect(await plans.times("burst.continue")).toBe(1);
});

test("plan_waits_for_place: the third reply says that it waits, and then comes", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project, plans } = await onPlan(ws);
  for (const title of ["Refunds", "Taxes"]) {
    const { id } = await ws.call("session.create", {
      project_id: project,
      title,
    });
    await plans.tool.reply(answers(title, "@wait go"));
    await ws.call("session.send_message", { session_id: id, text: "Hm?" });
    await expect
      .poll(async () => await ws.call("message.list", { session_id: id }))
      .toMatchObject({ messages: [{}, { body: { text: title } }] });
  }
  await ws.open("projects", "session", session);
  await send(page, "And then?");
  const waits = main(page).getByText("waits for another reply");
  await expect(waits.first()).toBeVisible();
  // It is no question, and nobody has to do anything.
  await expect(bar(page)).toHaveCount(0);
  await plans.tool.reply("Then the tax.");
  await plans.tool.go("go");
  await expect(main(page)).toContainText("Then the tax.");
  await expect(waits).toHaveCount(0);
});

test("plan_reply_ended: a reply that a key may have paid for leads to the sign-in", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, plans } = await onPlan(ws);
  await plans.tool.reply(paidByKey());
  await held(ws, session, "plan_paid_by_key");
  const end = page.locator('.end[data-end="plan_paid_by_key"]');
  await expect(end).toContainText("may have been paid with that key");
  await expect(main(page)).not.toContainText("On your plan");
  await expect(main(page)).toContainText("Cost unknown");
  await expect(main(page)).not.toContainText("Too late.");
  await expect(end.getByRole("button", { name: /again/ })).toBeVisible();
  await end.getByRole("link", { name: "Sign in with a plan" }).click();
  await expect(heading(page)).toHaveText("Models and keys");
  await expect(place(page, "claude_plan")).toBeInViewport();
});

// An engine that can't use any -------------------------------------------------------

test("without_plans: nothing is there of them, and nothing promises them", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  await (await Plans.begin(ws.goober)).without("claude_plan", "chatgpt");
  await page.reload();
  const PLAN = /ChatGPT|\bplans?\b|Claude/i;
  const step = page.locator('[data-step="model"]');
  await expect(step).toContainText("an API key, or a LiteLLM of your own.");
  await expect(step).not.toContainText("ChatGPT");
  await ws.open("home", "models");
  await expect(page.locator(".places h2")).toHaveText([
    "An API key",
    "LiteLLM",
  ]);
  await expect(main(page)).not.toContainText(PLAN);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await ws.open("home");
  await expect(step).toContainText("An API key, or a LiteLLM of your own.");
  await expect(step).not.toContainText(PLAN);
  await ws.open("settings", "keys");
  await expect(page.locator(".places h2")).toHaveText([
    "An API key",
    "LiteLLM",
  ]);
  await expect(main(page)).not.toContainText(PLAN);
  await expect(page.getByRole("alert")).toHaveCount(0);

  await page.keyboard.press("Meta+k");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("combobox").fill("chatgpt");
  // What was typed can always begin a session. Nothing else is found.
  await expect(dialog.getByRole("option")).toHaveText([
    /^Start a session about/,
  ]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.open("agents", "new");
  await expect(
    page.locator(".model-group[data-provider] .model-place"),
  ).toHaveText(["Your Anthropic key"]);
  await expect(page.locator(".model-list legend")).not.toContainText([PLAN]);
});

// How it looks -----------------------------------------------------------------------

test("models_place_looks: every look, small windows and large text", async ({
  ws,
}) => {
  test.slow();
  const { page } = ws;
  await new Installed(ws).shell("");
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const plans = await Plans.begin(ws.goober, ON_MAX);
  for (const look of [
    { "look.palette": "charcoal" },
    { "look.palette": "paper" },
    { "look.palette": "high_contrast" },
    { "look.palette": "charcoal", "look.size": 18, "look.space": "roomy" },
  ] as const) {
    for (const [key, value] of Object.entries(look))
      await ws.call("settings.set", { key, value } as never);
    const root = page.locator("html");
    await expect(root).toHaveAttribute("data-palette", look["look.palette"]);
    for (const [width, height] of [
      [1440, 900],
      [1024, 700],
      [860, 600],
    ] as const) {
      await toSize(ws, width, height);
      for (const at of [
        ["home", "models"],
        ["home", "limits"],
        ["settings", "keys"],
        ["settings", "limits"],
        ["agents", "new"],
      ]) {
        await ws.open(...at);
        const where = `${at.join("/")} ${width} ${JSON.stringify(look)}`;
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
  await plans.use("claude_plan");
  await ws.open("home", "models");
  await expectReachable(page);
  await ws.open("settings", "keys");
  await expectReachable(page);
});
