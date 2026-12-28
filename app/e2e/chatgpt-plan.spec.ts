// Agents on a ChatGPT plan, from the sign-in to what they say and why they can't.
// The engine is the real one, and OpenAI is the stand-in of openai.ts: it counts
// what reaches it. How the sign-in looks is in chatgpt.spec.ts.

import type { Page } from "@playwright/test";
import { OpenAi } from "./openai.ts";
import { Installed } from "./stand-ins.ts";
import { come, itemOn } from "./waiting.ts";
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

const main = (page: Page) => page.getByRole("main");
const talk = (page: Page) => page.locator(".session-body > .talk");
const field = (page: Page) => talk(page).locator("textarea");
const bar = (page: Page) => page.locator('[data-bar="question"]');
const group = (page: Page) =>
  page.locator('.model-group[data-provider="chatgpt"]');
const rows = (page: Page) => group(page).getByRole("radio");
const notice = (page: Page) => page.locator(".goes-to-plan");

/** A name that somebody wrote stands apart from the sentence around it. */
const marked = (name: string) => `\u2068${name}\u2069`;
const SOL = marked("Sol");
const TRAINING =
  "With a ChatGPT plan, OpenAI's settings for your ChatGPT account apply. Unless you opted out there, OpenAI may train on what your agents read, unlike with an API key.";

/** Say something in the session that is open. */
async function send(page: Page, text: string): Promise<void> {
  await field(page).fill(text);
  await page.keyboard.press("Enter");
  await expect(page.locator("[data-unsent]")).toHaveCount(0);
}

/** An agent on the plan. */
async function makeSol(ws: Workspace): Promise<string> {
  const { agent } = await ws.call("agent.create", {
    handle: "sol",
    name: "Sol",
    provider: "chatgpt",
    model: "gpt-sol",
  });
  return agent.id;
}

/** Somebody who has only this plan, and a session that nobody has said a word in. */
async function onlyPlan(ws: Workspace, openai: OpenAi) {
  await openai.signIn(ws);
  const sol = await makeSol(ws);
  const { project } = await ws.project([sol]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
  });
  await ws.open("projects", "session", session);
  return { sol, project, session };
}

/** A session in which two agents with keys have talked, and one more agent. */
async function besideKeys(ws: Workspace, openai: OpenAi) {
  const talk = await ws.answered();
  await openai.signIn(ws);
  return { ...talk, sol: await makeSol(ws) };
}

// The list of models ---------------------------------------------------------------

test("chatgpt_asked_on_click: OpenAI hears nothing until the user opens the list", async ({
  ws,
  openai,
}) => {
  const { margo, session, sol } = await besideKeys(ws, openai);
  await ws.call("session.add_agent", { session_id: session, agent_id: sol });
  const signIns = openai.signIns;
  // The app begins anew, and the engine goes on with the sign-in that it has.
  await ws.goober.close();
  await ws.launch();
  const { page } = ws;
  for (const place of [
    ["home"],
    ["home", "models"],
    ["settings", "keys"],
    ["settings", "limits"],
    ["agents"],
    ["agents", margo],
    ["agents", sol],
    ["projects", "session", session],
  ])
    await ws.open(...place);
  await expect(field(page)).toBeVisible();
  await page.reload();
  await expect(field(page)).toBeVisible();
  expect(openai.lists).toBe(0);
  expect(openai.asked).toEqual([]);
  expect(openai.signIns).toBe(signIns);

  // Without the list a model has no other name than its id.
  await ws.open("agents", sol);
  await expect(page.locator("[data-model]")).toContainText("gpt-sol");
  await page.getByRole("button", { name: "Change model" }).click();
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).first()).toBeChecked();
  await expect(rows(page).first()).toBeFocused();
  expect(openai.lists).toBe(1);
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.locator("[data-model] .about")).toContainText("Sol");

  // The engine keeps it for this sign-in, so a second look costs nothing.
  await page.getByRole("button", { name: "Change model" }).click();
  await expect(rows(page)).toHaveCount(2);
  await ws.open("agents", "new");
  await expect(rows(page)).toHaveCount(2);
  expect(openai.lists).toBe(1);
  expect(openai.asked).toEqual([]);
});

test("chatgpt_list_on_its_way: nothing to type while it comes, and the first one after that", async ({
  ws,
  openai,
}) => {
  await openai.signIn(ws);
  const { page } = ws;
  const letGo = openai.holdModels();
  await ws.open("agents", "new");
  await expect(group(page)).toContainText(
    "Getting the list of its models from OpenAI.",
  );
  await expect(group(page).getByRole("button")).toHaveCount(0);
  await expect(page.getByLabel("The model's id")).toHaveCount(0);
  // Nobody is told that they have done something wrong.
  await page.getByLabel("Name", { exact: true }).fill("Sol");
  const add = page.getByRole("button", { name: `Add ${SOL}` });
  await add.click();
  await expect(main(page)).toContainText(
    "Goober is still getting the list of models.",
  );
  expect(await violations(page)).toEqual([]);
  letGo();
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).first()).toBeChecked();
  await expect(main(page)).not.toContainText("still getting");
  await add.click();
  await expect(page.locator("[data-model]")).toHaveAttribute(
    "data-model",
    "gpt-sol",
  );
  expect(openai.lists).toBe(1);
});

test("empty_list_says_why: the reason and the way to it, and never an error page", async ({
  ws,
  openai,
}) => {
  await openai.signIn(ws, false);
  const { page } = ws;
  await ws.open("agents", "new");
  await expect(group(page)).toContainText(
    "The list of its models comes once your limits for plans are chosen.",
  );
  await expect(
    group(page).getByRole("link", { name: "Choose limits" }),
  ).toBeVisible();
  // Nobody is asked before that.
  expect(openai.lists).toBe(0);
  await ws.call("limits.set_plan", {
    burst_ask: { requests: 20 },
    daily_stop: { requests: 300 },
  });

  const why: [typeof openai.noModels, said: string, way: string][] = [
    [
      { status: 403, code: "subscription_sharing_user_not_eligible" },
      "OpenAI doesn't let this ChatGPT account answer in other apps, so the list of its models isn't here. You can sign in with another account.",
      "Open Models and keys",
    ],
    [
      { status: 403, code: "chatpass_v2_not_here" },
      "OpenAI doesn't let Goober use your ChatGPT plan for this, so the list of its models isn't here. Sign out and in again once.",
      "Open Models and keys",
    ],
    [
      { status: 403, code: "something_new" },
      "OpenAI didn't give Goober the list of its models, for a reason that Goober doesn't know. You can enter a model by its id below.",
      "Look again",
    ],
    [
      { status: 500, code: "server_error" },
      "The list of its models didn't come from OpenAI this time. You can enter a model by its id below.",
      "Look again",
    ],
  ];
  for (const [answer, said, way] of why) {
    openai.noModels = answer;
    await ws.open("agents");
    await ws.open("agents", "new");
    await expect(group(page)).toContainText(said);
    await expect(
      group(page)
        .getByRole("button", { name: way })
        .or(group(page).getByRole("link", { name: way })),
    ).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(main(page)).not.toContainText(/canary|chatpass|something_new/);
    expect(await violations(page), said).toEqual([]);
  }

  // Each look is one question to OpenAI, and the keyboard stays where it was.
  const { lists } = openai;
  const look = group(page).getByRole("button", { name: "Look again" });
  await look.click();
  await expect.poll(() => openai.lists).toBe(lists + 1);
  await expect(look).toBeFocused();
  openai.noModels = undefined;
  await expect(look).toBeEnabled();
  await look.press("Enter");
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).first()).toBeFocused();
  expect(openai.lists).toBe(lists + 2);
});

// In a session ---------------------------------------------------------------------

test("chatgpt_used_up: the first reply, nothing left, and the next try", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { session } = await onlyPlan(ws, openai);
  openai.replies.push({ text: "Then the tax." });
  await send(page, "What comes first?");
  await expect(talk(page)).toContainText("Then the tax.");
  await ws.quiet(session);
  expect(openai.asked).toHaveLength(1);

  openai.replies.push({
    status: 429,
    code: "subscription_sharing_usage_limit_exceeded",
  });
  await send(page, "And then?");
  await expect(bar(page)).toHaveAttribute("data-code", "plan_used_up");
  await expect(bar(page)).toContainText(
    "ChatGPT says that there's no usage left for this right now.",
  );
  // No time came with it, and there is no other place with models.
  await expect(bar(page)).toContainText(
    "You can wait, or add another way to get models.",
  );
  await expect(bar(page)).not.toContainText(/until|another model|credits/);
  await expect(
    bar(page).getByRole("link", { name: "Open Models and keys" }),
  ).toBeVisible();
  // It is said once here, and not below the field as well.
  await expect(page.locator(".using-plan")).toContainText(
    "Using your ChatGPT plan.",
  );
  expect(await violations(page)).toEqual([]);

  // Nothing goes out by itself.
  await ws.open("home");
  await come(page);
  await expect(itemOn(page)).toContainText(
    "ChatGPT says that there's no usage",
  );
  await ws.open("projects", "session", session);
  await expect(bar(page)).toBeVisible();
  expect(openai.asked).toHaveLength(2);
  openai.replies.push({ text: "Then the total." });
  await bar(page).getByRole("button", { name: "Try again" }).click();
  await expect(talk(page)).toContainText("Then the total.");
  await expect(bar(page)).toHaveCount(0);
  await ws.quiet(session);
  expect(openai.asked).toHaveLength(3);
});

test("chatgpt_says_no: each reason above the field, in the inbox and at the end of a reply", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { session } = await onlyPlan(ws, openai);
  const held: [code: string, ours: string, title: string, text: string][] = [
    [
      "subscription_sharing_usage_unavailable",
      "chatgpt_usage_unknown",
      "OpenAI can't check your ChatGPT plan right now.",
      "Nothing is wrong with your sign-in. Try again in a moment.",
    ],
    [
      "subscription_sharing_user_not_eligible",
      "chatgpt_not_eligible",
      "OpenAI doesn't let this ChatGPT account answer in other apps.",
      "Sign in with another account, or add other models.",
    ],
    [
      "chatpass_v2_not_here",
      "chatgpt_not_allowed",
      "OpenAI doesn't let Goober use your ChatGPT plan for this.",
      "Sign out and in again once, or add other models.",
    ],
    [
      "subscription_sharing_unsupported_capability",
      "chatgpt_unsupported",
      `OpenAI didn't take what ${SOL} sent.`,
      "A newer Goober may help. Until then add other models.",
    ],
    [
      "something_new",
      "chatgpt_unavailable",
      `OpenAI turned ${SOL} away. Goober doesn't know why.`,
      "Try again later, or add other models.",
    ],
  ];
  for (const [at, [code, ours, title, text]] of held.entries()) {
    openai.replies.push({ status: 403, code });
    if (at === 0) await send(page, "What comes first?");
    else await bar(page).getByRole("button", { name: "Try again" }).click();
    await expect(bar(page)).toHaveAttribute("data-code", ours);
    await expect(bar(page)).toContainText(title);
    await expect(bar(page)).toContainText(text);
    await expect(main(page)).not.toContainText(/canary|chatpass|subscription_/);
    expect(await violations(page), ours).toEqual([]);
  }
  await come(page);
  await expect(itemOn(page)).toContainText(`OpenAI turned ${SOL} away.`);
  await expect(itemOn(page)).toContainText(`${SOL} waits until you try again.`);

  await ws.open("projects", "session", session);
  openai.replies.push({ text: "Then the", end: "failed" });
  await bar(page).getByRole("button", { name: "Try again" }).click();
  await expect(talk(page)).toContainText("OpenAI broke this reply off.");
  await ws.quiet(session);
  openai.replies.push({ text: "Then the", end: "incomplete" });
  await send(page, "And then?");
  await expect(talk(page)).toContainText("OpenAI ended this reply early.");
  await ws.quiet(session);
  await expect(bar(page)).toHaveCount(0);
});

test("chatgpt_signed_out: in the middle of a reply, and back in from there", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { session, sol } = await onlyPlan(ws, openai);
  // There are other places with models, so this isn't the first run again.
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.call("limits.set", {
    burst_ask: { micro_usd: 2_000_000 },
    daily_stop: { micro_usd: 10_000_000 },
  });
  openai.replies.push({ text: "Then the tax,", end: "open" });
  await send(page, "What comes first?");
  await expect(talk(page)).toContainText("Then the tax,");
  await ws.call("chatgpt.sign_out", {});
  // What was there stays, and nothing more comes.
  await expect(talk(page)).toContainText("You aren't signed in with ChatGPT.");
  await expect(talk(page)).toContainText("Then the tax,");

  // Home says one thing, and not that the agent answers as well.
  await ws.open("home");
  await expect(main(page)).toContainText(`${SOL} can't answer right now.`);
  await expect(main(page)).not.toContainText(`${SOL} answers`);

  await ws.open("projects", "session", session);
  await expect(bar(page)).toHaveAttribute("data-code", "chatgpt_signed_out");
  await expect(bar(page)).toContainText(
    `${SOL} can't answer until you sign in.`,
  );
  await come(page);
  await expect(itemOn(page)).toContainText(
    `${SOL} waits until you sign in and try again.`,
  );
  await ws.open("projects", "session", session);
  expect(openai.asked).toHaveLength(1);
  const saysYes = await openai.insteadOfBrowser(ws);
  await bar(page).getByRole("link", { name: "Continue with ChatGPT" }).click();
  const place = page.locator('[data-place="chatgpt"]');
  const next = place.getByRole("button", { name: "Continue in the browser" });
  await place
    .getByRole("button", { name: "Continue with ChatGPT" })
    .or(next)
    .first()
    .click();
  await next.click();
  await saysYes();
  await ws.open("projects", "session", session);
  await expect(bar(page)).toContainText(`${SOL} can answer now.`);
  openai.replies.push({ text: "Then the total." });
  await bar(page).getByRole("button", { name: "Try again" }).click();
  await expect(talk(page)).toContainText("Then the total.");
  await ws.quiet(session);
  expect(openai.asked).toHaveLength(2);
  expect((await ws.call("agent.get", { id: sol })).agent.provider).toBe(
    "chatgpt",
  );
});

// Who gets to read what was said ---------------------------------------------------

test("chatgpt_join_notice: said before the click that adds it, and only where something was said", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  const { session, project, margo, finch, sol } = await besideKeys(ws, openai);
  await ws.open("projects", "session", session);
  const add = page.getByRole("button", { name: "Add agent" });
  const form = page.getByRole("form", {
    name: "Add an agent to this session",
  });
  const who = form.getByLabel("Who joins");
  await add.click();
  await who.selectOption({ label: `${SOL}, @sol` });
  await expect(form.locator(".goes-to-plan")).toHaveText(
    `${TRAINING} How to opt out`,
  );
  await expect(
    form.getByRole("link", { name: "How to opt out" }),
  ).toHaveAttribute(
    "href",
    "https://help.openai.com/en/articles/7730893-data-controls-in-chatgpt",
  );
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);
  // It asks nothing: one click, and the agent takes part.
  await form.getByRole("button", { name: "Add", exact: true }).click();
  await expect(form).toHaveCount(0);
  await expect(page.locator('[data-bar="joined"]')).toContainText(SOL);
  expect(openai.asked).toEqual([]);

  // With a key there is nothing of it.
  const { agent: rook } = await ws.call("agent.create", {
    handle: "rook",
    name: "Rook",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  const { id: keys } = await ws.call("session.create", {
    project_id: project,
    title: "Refunds",
  });
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", { session_id: keys, text: "Hm?" });
  await ws.quiet(keys);
  await ws.open("projects", "session", keys);
  await add.click();
  await who.selectOption({ label: `${marked("Rook")}, @rook` });
  await expect(
    form.getByRole("button", { name: "Add", exact: true }),
  ).toBeVisible();
  await expect(notice(page)).toHaveCount(0);
  await expect(main(page)).not.toContainText("train");
  await form.getByRole("button", { name: "Cancel" }).click();

  // Somebody who is only mentioned joins with one click as well.
  await field(page).fill("@sol And you?");
  const outside = page.locator('[data-bar="outside"]');
  await expect(outside).toContainText(
    `Once added, ${SOL} reads everything said here so far. ${TRAINING}`,
  );
  await field(page).fill("@rook And you?");
  await expect(outside).toContainText(marked("Rook"));
  await expect(notice(page)).toHaveCount(0);
  await field(page).fill("");

  // A new agent for this session, and one for a channel.
  await add.click();
  await form.getByRole("link", { name: "New agent" }).click();
  await expect(rows(page)).toHaveCount(2);
  await rows(page).first().check();
  await expect(notice(page)).toContainText(TRAINING);
  await page
    .locator('.model-group[data-provider="anthropic"]')
    .getByRole("radio")
    .first()
    .check();
  await expect(notice(page)).toHaveCount(0);
  await ws.open("agents", "new");
  await rows(page).first().check();
  await expect(notice(page)).toHaveCount(0);

  // An agent that is moved to the plan takes along what it can read.
  await ws.open("agents", margo, "model");
  await expect(notice(page)).toHaveCount(0);
  await rows(page).first().check();
  await expect(notice(page)).toContainText(
    `${marked("Margo")} takes part in sessions that have begun. Everything said there so far goes to OpenAI once ${marked("Margo")} is asked. ${TRAINING}`,
  );
  expect(await violations(page)).toEqual([]);
  // One that takes part in nothing yet does not.
  await ws.open("agents", rook.id, "model");
  await rows(page).first().check();
  await expect(notice(page)).toHaveCount(0);
  for (const id of [margo, finch, rook.id])
    expect((await ws.call("agent.get", { id })).agent.provider).not.toBe(
      "chatgpt",
    );
  expect((await ws.call("agent.get", { id: sol })).agent.provider).toBe(
    "chatgpt",
  );

  // Nothing was said here yet, so there is nothing to read.
  const { id: empty } = await ws.call("session.create", {
    project_id: project,
  });
  await ws.open("projects", "session", empty);
  await add.click();
  await who.selectOption({ label: `${SOL}, @sol` });
  await expect(notice(page)).toHaveCount(0);
  expect(openai.asked).toEqual([]);
});

test("chatgpt_join_notice: a plan in place of a key says it beside that button", async ({
  ws,
  openai,
}) => {
  const { page } = ws;
  await openai.signIn(ws);
  await ws.call("limits.set", {
    burst_ask: { micro_usd: 2_000_000 },
    daily_stop: { micro_usd: 10_000_000 },
  });
  // One that Goober has a price for, and that is on the plan as well.
  const known = await ws.call("models.list", { provider: "openai" });
  const model = known.models.find(({ rates }) => rates !== null)?.id ?? "";
  openai.models = [[model, "The same one"]];
  const { agent } = await ws.call("agent.create", {
    handle: "gil",
    name: "Gil",
    provider: "openai",
    model,
  });
  const { project } = await ws.project([agent.id]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
  });
  // The plan is only offered for a model that OpenAI has listed for it.
  await ws.open("agents", "new");
  await expect(rows(page)).toHaveCount(1);
  await ws.open("projects", "session", session);
  await send(page, "What comes first?");
  await expect(bar(page)).toHaveAttribute("data-code", "no_key");
  await expect(
    bar(page).getByRole("button", { name: "Use your ChatGPT plan instead" }),
  ).toBeVisible();
  await expect(bar(page)).toContainText(TRAINING);
  expect(await violations(page)).toEqual([]);
  await ws.open("home");
  await expect(
    main(page).getByRole("button", { name: "Use your ChatGPT plan instead" }),
  ).toBeVisible();
  await expect(main(page)).toContainText(TRAINING);
});
