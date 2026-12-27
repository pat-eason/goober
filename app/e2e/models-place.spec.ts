// Where agents get their models: a plan that the user has, a key, or a proxy of
// their own. One question in setup, the same four in the settings, and what a
// session says while a plan can't be used.
//
// What the engine says about plans comes from plans.ts. No test signs in anywhere
// or finds a coding tool that is installed.

import { chmod, mkdir, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import type { ClaudePlanState } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { NO_TOOL, ON_MAX, Plans, SIGNED_OUT } from "./plans.ts";
import { Installed } from "./stand-ins.ts";
import { screenOf } from "./terminals.ts";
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
const found = (page: Page, id: string) =>
  place(page, id).locator(".place-found");
const box = (page: Page) => page.locator(".home-card textarea");
const field = (page: Page) => page.locator("textarea").last();
const bar = (page: Page) => page.locator('[data-bar="question"]');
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
  (await plans.kept()).asked.flatMap(([method]) =>
    BY_CLICK.includes(method) ? [method] : [],
  );

/** Whether agents may use the Claude plan. It begins as off. */
const inUse = async (ws: Workspace) => {
  const key = "providers.claude_plan.enabled";
  return (await ws.call("settings.get", { keys: [key] }))[key];
};

/** From the page, so that what stands in for the engine hears it. */
const ask = (ws: Workspace, method: string, params: object) =>
  ws.page.evaluate(
    ([method, params]) =>
      window.goober.invoke(method as "settings.get", params),
    [method, params] as const,
  );

/** The user is back from another program, where something has changed. */
async function changed(ws: Workspace, plans: Plans, state: ClaudePlanState) {
  await plans.claude(state);
  // Coming back twice at once is one question.
  await ws.page.waitForTimeout(1_050);
  await plans.back();
}

/** Margo answers on that plan, in a session where she has answered before. */
async function onPlan(ws: Workspace) {
  const talk = await ws.answered();
  await new Installed(ws).shell("");
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await plans.use("claude_plan");
  await ask(ws, "agent.update", {
    id: talk.margo,
    provider: "claude_plan",
    model: "claude-opus-5-5",
  });
  return { ...talk, plans };
}

/** What the engine wants to know next, whatever is asked. */
async function held(
  ws: Workspace,
  plans: Plans,
  session: string,
  question: { code: string; plan?: { resets_at?: number } },
) {
  // Behind it the engine has a question of its own.
  await ws.call("secrets.delete", { provider: "anthropic" });
  await plans.round({ question });
  await ws.open("projects", "session", session);
  await field(ws.page).fill("And then?");
  await ws.page.keyboard.press("Enter");
  await expect(bar(ws.page)).toHaveAttribute("data-code", question.code);
}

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
  await expect(main(page)).toContainText("If usage credits are on");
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
  await ws.script([{ text: ["With the prices."] }]);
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
  expect((await plans.kept()).agents).toEqual({
    [`${agent?.id}`]: "claude_plan",
  });
});

test("models_place_keys: the same with the keyboard only", async ({ ws }) => {
  const { page } = ws;
  await new Installed(ws).shell("");
  await Plans.begin(ws.goober, ON_MAX);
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
  await ws.script([{ text: ["With the prices."] }]);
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
      "Claude Code is signed in with your Claude plan.",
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
  await expect(main(page)).not.toContainText("Sign in with Claude");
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
  await ask(ws, "agent.create", {
    handle: "margo",
    name: "Margo",
    provider: "claude_plan",
    model: "sonnet",
  });
  const [margo] = (await ws.call("agent.list", {})).items;
  const { project } = await ws.project([margo?.id ?? ""]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  await ws.script([{ text: ["Yes."] }]);
  await ask(ws, "session.send_message", { session_id: session, text: "Hm?" });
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
  await silent("agents", margo?.id ?? "");
  await silent("agents", margo?.id ?? "", "model");
  await silent("agents", "new");
  await silent("settings", "limits");
  await expect(page.locator(".limits")).toHaveCount(1);
  await silent("settings", "notifications");
  // Whoever looks for the other limits finds them.
  await ws.open("settings", "limits", "limits.daily_stop");
  await expect(page.locator(".limits")).toHaveCount(2);

  await plans.claude(SIGNED_OUT);
  await held(ws, plans, session, { code: "plan_signed_out" });
  await silent("projects", "session", session);
  await silent("home");
  // What began to wait while the page was opening is behind a button.
  const show = button(page, "Show it");
  await expect(show.or(main(page).getByText(SIGNED_OUT_SAYS))).toBeVisible();
  if (await show.isVisible()) await show.click();
  await expect(main(page)).toContainText(SIGNED_OUT_SAYS);
  await silent("home");
  await expect(link(page, "Models and keys")).toHaveCount(0);

  // A list with nothing but used up models would be no way out.
  await plans.claude({
    ...ON_MAX,
    used_up: { resets_at: null, credits: "no" },
  });
  await plans.round({ question: { code: "plan_used_up", plan: {} } });
  await ws.open("projects", "session", session);
  await page.reload();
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
  await ws.project(all.map(({ id }) => id));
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
  await expect(main(page)).not.toContainText("can't answer");
  expect(await inUse(ws)).toBe(true);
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
  await expect
    .poll(async () => (await plans.kept()).agents)
    .toEqual({
      [margo]: "claude_plan",
    });
  const said = page.locator(".toast");
  await expect(said).toContainText(
    `${MARGO} answers with your Claude plan now, and not with a key for Anthropic. The model is the same.`,
  );
  await said.getByRole("button", { name: "Undo" }).click();
  await expect.poll(async () => (await plans.kept()).agents).toEqual({});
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
  const { session } = await ws.answered();
  await new Installed(ws).shell("");
  await ws.open("projects", "session", session);
  await expect(field(page)).toBeVisible();
  await expect(main(page)).not.toContainText("Using your");
  await expect(link(page, /^Manage usage/)).toHaveCount(0);

  const plans = await Plans.begin(ws.goober, ON_MAX);
  await plans.use("claude_plan");
  const [margo] = (await ws.call("agent.list", {})).items;
  await ask(ws, "agent.update", { id: margo?.id, provider: "claude_plan" });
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
  await held(ws, plans, session, { code: "plan_signed_out" });
  await expect(bar(page)).toContainText(SIGNED_OUT_SAYS);
  const looks = async () =>
    (await plans.kept()).asked.filter(([it]) => it === "claude_plan.state")
      .length;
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
  await expect(bar(page).locator(".button").first()).toHaveText("Try again");
});

test("plan_question: from the session to the sign-in, and back to it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, plans } = await onPlan(ws);
  await plans.claude(SIGNED_OUT);
  await held(ws, plans, session, { code: "plan_signed_out" });
  await bar(page).getByRole("link", { name: "Sign in" }).click();
  await expect(place(page, "claude_plan")).toBeInViewport();
  await expect(found(page, "claude_plan")).toContainText("isn't signed in");
  await changed(ws, plans, ON_MAX);
  const back = link(page, /^Back to .*Payment step/).last();
  await expect(back).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(bar(page)).toContainText(`${MARGO} can answer now.`);
});

test("plan_used_up: until when, two ways, and never a key by itself", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo, session, plans } = await onPlan(ws);
  const at = Date.now() + 3 * 3_600_000;
  await plans.claude({
    ...ON_MAX,
    used_up: { resets_at: at, credits: "no" },
  });
  await held(ws, plans, session, {
    code: "plan_used_up",
    plan: { resets_at: at },
  });
  const time = await page.evaluate(
    (at) =>
      new Date(at).toLocaleTimeString("en-US", {
        hour: "numeric",
        minute: "2-digit",
      }),
    at,
  );
  await expect(bar(page)).toContainText("used up until");
  await expect(bar(page)).toContainText(time);
  await expect(
    bar(page).getByRole("link", { name: "Choose another model" }),
  ).toBeVisible();

  // Without a time none is said.
  await plans.claude({
    ...ON_MAX,
    used_up: { resets_at: null, credits: "no" },
  });
  await plans.round({ question: { code: "plan_used_up", plan: {} } });
  await page.reload();
  await expect(bar(page)).toContainText("used up for now");
  await expect(bar(page)).not.toContainText("until");
  // There is a key as well, and Margo is still on the plan.
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await page.waitForTimeout(500);
  expect((await plans.kept()).agents).toEqual({ [margo]: "claude_plan" });
});

test("plan_usage_credits: the user says yes, once, and only by a click", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, plans } = await onPlan(ws);
  await held(ws, plans, session, { code: "plan_usage_credits", plan: {} });
  await expect(bar(page)).toContainText("money");
  const asked = async (method: string) =>
    (await plans.kept()).asked.filter(([it]) => it === method).length;
  expect(await asked("burst.continue")).toBe(0);
  const settings = await ws.call("settings.get", {});
  await bar(page).locator(".buttons .button").first().click();
  await expect.poll(() => asked("burst.continue")).toBe(1);
  // A yes is for this once, and no setting has it.
  expect(await ws.call("settings.get", {})).toEqual(settings);
  expect(await asked("settings.set")).toBe(0);
});

test("plan_reply_ended: a reply that a key may have paid for leads to the sign-in", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, plans } = await onPlan(ws);
  await ws.open("projects", "session", session);
  await ws.script([{ text: ["Then "], open: true }]);
  await field(page).fill("And then?");
  await page.keyboard.press("Enter");
  await expect(main(page)).toContainText("Then");
  await plans.round({ end: "plan_paid_by_key" });
  await ws.more({ error: { code: "interrupted" } });
  const end = page.locator('.end[data-end="plan_paid_by_key"]');
  await expect(end).toContainText("may have been paid with that key");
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
