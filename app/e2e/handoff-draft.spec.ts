// "Ask Margo to write this": an agent writes the text that a coding tool gets, from the
// whole conversation. Nothing is sent before the user has seen who writes it and who
// pays, nothing that they have typed is lost, and what comes back is on the screen
// before it counts.

import type { HandoffDraftOffer } from "@goober/protocol";
import type { Locator } from "@playwright/test";
import { answers, withCredits } from "./claude-tool.ts";
import { filesWith } from "./find.ts";
import { Handoff } from "./handoff.ts";
import { holdBack } from "./held.ts";
import { addTask } from "./plan.ts";
import { ON_MAX, Plans } from "./plans.ts";
import { toastOn } from "./waiting.ts";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const MESSAGE = "Then partial refunds stay out of it.";
const DRAFT = `Add a refund button to the order page, below the total.

- Refunds go through \`src/payments/client.ts\`.
- Two clicks must not refund twice.

Partial refunds are not part of this.`;
/** As a name is in a sentence, so what it holds can't turn the rest around. */
const named = (name: string) => `\u2068${name}\u2069`;
const MARGO = named("Margo");
const WRITE = `Ask ${MARGO} to write this`;
/** Where tasks go along, and the text is beside them. */
const WRITE_BACKGROUND = `Ask ${MARGO} to write the background`;
const ONCE_MORE = `Ask ${MARGO} once more`;
const AGAIN = `Ask ${MARGO} to write it again`;
const FIREWORKS = "accounts/fireworks/models/any";

/** Ten minutes of talk, and the page with what was said last. */
async function talked(ws: Workspace): Promise<Handoff> {
  const it = await Handoff.open(ws);
  await it.says("Two clicks are the risk.", "What can go wrong?");
  await it.says(MESSAGE, "Leave partial ones out.");
  return it;
}

async function onThePage(ws: Workspace): Promise<Handoff> {
  const it = await talked(ws);
  await it.fromTop.click();
  await it.is("ready");
  await expect(it.button(WRITE)).toBeVisible();
  return it;
}

/** Another agent of this conversation. */
async function join(
  ws: Workspace,
  it: Handoff,
  name: string,
  provider: string,
  model: string,
): Promise<string> {
  const { agent } = await ws.call("agent.create", {
    handle: name.toLowerCase(),
    name,
    provider,
    model,
    persona: "Builds.",
  });
  await ws.call("session.add_agent", {
    session_id: it.session,
    agent_id: agent.id,
  });
  return agent.id;
}

const placeholder = (it: Handoff) => it.at.locator(".skeleton");
const row = (it: Handoff) => it.at.locator(".handoff-draft");
const ended = (it: Handoff) => it.at.locator(".handoff-ended");
const source = (it: Handoff) => it.at.locator(".handoff-from").first();
/** What is being written from this conversation, as the engine has it. */
const running = async (ws: Workspace, { session }: Handoff) =>
  (await ws.call("handoff.draft_price", { session_id: session })).running;

/** The text begins, and ends only when the test says so. */
async function begins(ws: Workspace, it: Handoff, words = WRITE) {
  await ws.script([{ text: [DRAFT.slice(0, 30)], open: true }]);
  await it.button(words).click();
  await expect(it.button("Stop")).toBeVisible();
  await expect.poll(() => running(ws, it)).not.toBeNull();
}
const ends = (ws: Workspace, more = "") =>
  ws.more({ text: [DRAFT.slice(30) + more] });

const inAFrame = (ws: Workspace) =>
  ws.page.evaluate(async () => {
    for (let frames = 0; frames < 5; frames++)
      await new Promise(requestAnimationFrame);
  });

test("draft_whole: one click, the text of the page, and all of it is what the tool gets", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  // From what and for how much is beside the button, and nobody was asked.
  await expect(it.button(WRITE)).toHaveAccessibleDescription(
    /^From the whole conversation, up to \$0\.\d\d\b/,
  );
  const before = (await ws.requests()).length;
  await inAFrame(ws);
  expect((await ws.requests()).length).toBe(before);

  await begins(ws, it);
  await expect(placeholder(it)).toBeVisible();
  await expect(row(it)).toContainText(
    `${MARGO} is writing it from the whole conversation`,
  );
  // There is nothing on the page that could be started.
  await expect(it.start).toHaveCount(0);
  await expect(it.news).toContainText("You see all of it before anything");
  await expect(it.button("Edit")).toHaveCount(0);
  // The keyboard isn't at anything that costs or ends something.
  await expect(it.at.locator("h3[tabindex]")).toBeFocused();

  await ends(ws);
  await expect(source(it)).toContainText(
    `${MARGO} wrote this from 6 messages. It cost $0.`,
  );
  await it.isReady();
  expect(await it.text()).toContain(DRAFT);
  expect(await it.text()).not.toContain(MESSAGE);
  expect((await ws.requests()).length).toBe(before + 1);

  // Back and forth, for nothing. A double click is no way back at once.
  await it.button("Use the message again").dblclick();
  await inAFrame(ws);
  await expect(source(it)).toContainText(`This is what ${MARGO} said.`);
  await it.isReady();
  expect(await it.text()).toContain(MESSAGE);
  await it.button(`Use the text from ${MARGO}`).click();
  await it.isReady();
  expect((await ws.requests()).length).toBe(before + 1);

  const shown = await it.text();
  await it.start.click();
  const { text } = await it.given(await it.run());
  expect(text).toContain(DRAFT);
  expect(shown).toContain(text.trim());
});

test("draft_is_read: Start waits until all of it was on the screen", async ({
  ws,
}) => {
  await toSize(ws, 860, 600);
  const it = await onThePage(ws);
  const long = Array.from(
    { length: 40 },
    (_, at) => `Paragraph ${at + 1} says what is to be done.`,
  ).join("\n\n");
  await ws.script([{ text: [long] }]);
  await it.button(WRITE).click();
  await expect(source(it)).toContainText("wrote this from");
  await expect(it.readOn).toBeVisible();
  await expect(it.start).toHaveCount(0);
  expect(await it.readAll()).toBeGreaterThan(1);
  await expect(it.at.getByText("Paragraph 40")).toBeInViewport();
  await expect(it.start).toBeVisible();
});

test("draft_three_agents: who can't write is named with the reason, all with the keyboard", async ({
  ws,
}) => {
  const it = await talked(ws);
  const { page } = ws;
  await ws.call("secrets.set", { provider: "fireworks", key: "x" });
  await ws.call("price.set", {
    provider: "fireworks",
    model: FIREWORKS,
    input: 1,
    output: 1,
  });
  await join(ws, it, "Finch", "fireworks", FIREWORKS);
  // Nobody has given this one a key.
  await join(ws, it, "Ines", "openai", "gpt-5.5");
  await it.fromTop.click();
  await it.isReady();
  await expect(it.button(WRITE)).toBeVisible();

  await ws.script([{ text: [DRAFT] }], "fireworks");
  await it.button(WRITE).focus();
  await page.keyboard.press("Tab");
  await expect(it.button("Ask another agent")).toBeFocused();
  await page.keyboard.press("Enter");
  const menu = page.getByRole("menu");
  await expect(menu.getByRole("menuitem")).toHaveText([
    /^.*Ask .Finch. to write this up to \$/,
  ]);
  await expect(menu).toContainText(
    `${named("Ines")} can't write it, because there is no way to its model yet.`,
  );
  // What was said goes to a company that has read nothing of it so far.
  await expect(menu).toContainText(
    /Finch. answers through Fireworks.*Everything said here so far goes there too/,
  );
  await page.keyboard.press("Enter");
  await expect(menu).toHaveCount(0);
  await expect(source(it)).toContainText(`${named("Finch")} wrote this from`);
  // Whoever wrote it is the one who is asked from then on.
  await expect(
    it.button(`Ask ${named("Finch")} to write it again`),
  ).toBeVisible();
  // Whoever goes on with Return pays for nothing.
  const sent = (await ws.requests()).length;
  await page.keyboard.press("Enter");
  await inAFrame(ws);
  expect((await ws.requests()).length).toBe(sent);
  // From there the keyboard gets to all of it.
  await expectReachable(page);
  await it.isReady();
  await it.start.focus();
  await page.keyboard.press("Enter");
  expect((await it.given(await it.run())).text).toContain(DRAFT);
});

test("draft_nobody: without a way to a model, or without a word, there is no button", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  const other = await it.another("Taxes", "Later.");
  // The key went a moment ago, and the page doesn't know.
  await ws.call("secrets.delete", { provider: "anthropic" });
  await it.button(WRITE).click();
  await expect(ended(it)).toHaveAttribute("data-end", "refused");
  await expect(
    ended(it).getByRole("link", { name: "Add a key" }),
  ).toBeVisible();
  /** The page has heard who could write, and still says nothing about it. */
  const saysNothing = async (open: () => Promise<void>) => {
    const price = await holdBack(ws.goober, "handoff.draft_price");
    await open();
    await price.isAsked();
    await price.letThrough();
    await price.isOver();
    await expect(it.news).toBeVisible();
    await expect(it.button(/^Ask /)).toHaveCount(0);
  };
  await saysNothing(async () => {
    await other.show();
    await it.fromTop.click();
  });

  const { id } = await ws.call("session.create", {
    project_id: it.project,
    title: "Nothing yet",
  });
  await addTask(ws, it.project, id, "Add a refund button");
  await ws.page.evaluate((id) => {
    location.hash = `#/projects/session/${id}/plan`;
  }, id);
  await saysNothing(() => it.fromPlan.click());
});

test("draft_daily_stop: at the day's limit nothing is sent, and the way on is the limits", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  const sent = (await ws.requests()).length;
  await ws.call("limits.set", { daily_stop: { micro_usd: 1 } });
  await it.button(WRITE).click();
  await expect(ended(it)).toHaveAttribute("data-end", "refused");
  await expect(ended(it)).toContainText(/limit/);
  await expect(ended(it)).not.toContainText("cost");
  expect((await ws.requests()).length).toBe(sent);
  // The message is still there, and it can start.
  expect(await it.text()).toContain(MESSAGE);
  await expect(it.start).toBeVisible();

  await ended(it).getByRole("link", { name: "Open limits" }).click();
  await expect(ws.page).toHaveURL(/#\/settings\/limits/);
  await ws.call("limits.set", { daily_stop: { micro_usd: 10_000_000 } });
  await it.show("plan");
  await ws.script([{ text: [DRAFT] }]);
  await it.button(ONCE_MORE).click();
  await expect(source(it)).toContainText("wrote this from");
  await expect(ended(it)).toHaveCount(0);
});

test("draft_leave: the page can be left, and what was written is there afterwards", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  await begins(ws, it);
  await it.show();
  await it.fromTop.click();
  await expect(placeholder(it)).toBeVisible();
  await it.show();
  await ends(ws);
  const toast = toastOn(ws.page);
  await expect(toast).toContainText(
    `${MARGO} has written the text for your coding tool.`,
  );
  await toast.getByRole("link", { name: "Show it" }).click();
  await expect(source(it)).toContainText("wrote this from");
  await it.isReady();
  expect(await it.text()).toContain(DRAFT);
});

test("draft_start_without: a build with the old text ends it, and says what it cost", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  await begins(ws, it);
  await it.show();
  await it.fromTop.click();
  await it.button("Show the text that is there").click();
  await it.isReady();
  expect(await it.text()).toContain(MESSAGE);
  await it.start.click();
  const { text } = await it.given(await it.run());
  expect(text).toContain(MESSAGE);
  await expect.poll(() => running(ws, it)).toBeNull();
  await expect(toastOn(ws.page)).toContainText(
    /stopped writing, because the build has started with the text that was there\. It cost \$0\.\d+ at most\./,
  );
  // The next build begins without it.
  await it.show();
  await it.fromTop.click();
  await expect(source(it)).toContainText(`This is what ${MARGO} said.`);
  await expect(it.at).not.toContainText(DRAFT.slice(0, 30));
});

test("draft_typed_since: what the user has typed stays, and the other one waits beside it", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  await begins(ws, it);
  await it.button("Show the text that is there").click();
  await it.button("Edit").click();
  await it.field.fill("My own words.");
  await ends(ws);
  await expect(it.at).toContainText(
    `${MARGO} has written it. This text has changed since you asked, so it is still here.`,
  );
  await expect(it.field).toHaveValue("My own words.");
  await expect(it.field).toBeFocused();
  await it.button(`Use the text from ${MARGO}`).click();
  await it.isReady();
  expect(await it.text()).toContain(DRAFT);

  // Written again, their own is still two clicks away.
  await ws.script([{ text: ["Another one."] }]);
  await it.button(AGAIN).click();
  await expect(it.at.locator(".handoff-text")).toContainText("Another one.");
  await it.button("Use my text again").click();
  await it.isReady();
  expect(await it.text()).toContain("My own words.");
});

test("draft_marks: what was read before is said until the text is sent, also in the field", async ({
  ws,
}) => {
  const it = await talked(ws);
  await ws.call("project.set_agent_reading", { id: it.project, on: true });
  await ws.script([
    { asks: [{ tool: "list_files", arguments: { path: "" } }] },
    { text: ["There is a client for payments."] },
  ]);
  await ws.call("session.send_message", {
    session_id: it.session,
    text: "@margo look",
  });
  await ws.quiet(it.session);
  await it.fromTop.click();
  await ws.script([
    { text: [`${DRAFT}\n\nTASKS:\n- Add the button\n- Send the refund`] },
  ]);
  await it.button(WRITE).click();
  const mark = it.at.locator("[data-mark]");
  const words =
    "Written after reading files. It can repeat what somebody has put into one of them.";
  await expect(mark).toHaveText(words);
  await expect(it.at).toContainText(
    `${MARGO} also wrote a list of tasks. It isn't in this text.`,
  );
  await it.isReady();
  expect(await it.text()).not.toContain("Send the refund");

  await it.button("Edit").click();
  await expect(mark).toHaveText(words);
  await it.field.fill(`${DRAFT}\n\nAnd nothing else.`);
  await it.button("Done writing").click();
  await expect(source(it)).toContainText("You have changed it.");
  await expect(mark).toHaveText(words);
  // With a text that is nobody's but theirs it goes.
  await it.button("Use the message again").click();
  await expect(mark).toHaveCount(0);
});

test("draft_tasks: first the tasks, and the text as their background", async ({
  ws,
}) => {
  const it = await talked(ws);
  await addTask(ws, it.project, it.session, {
    title: "Add a refund button",
    details: "Below the total.",
    done_when: "An order can be refunded.",
  });
  await it.fromTop.click();
  await it.is("open_tasks");
  await begins(ws, it, WRITE_BACKGROUND);
  // The tasks don't wait for it.
  const confirm = it.bar.getByRole("button", { name: "Confirm 1 task" });
  await expect(confirm).toHaveAttribute("data-ready");
  await confirm.click();
  await it.is("ready");
  await expect(it.start).toHaveCount(0);
  await expect(it.news).toContainText("is writing the text");
  await ends(ws, "\n\nTASKS:\n- Add the button");
  await expect(it.at).toContainText(
    `${MARGO} also wrote a list of tasks. It isn't in this text, because your tasks go along by themselves.`,
  );
  await it.readAll();
  await it.start.click();
  const { text } = await it.given(await it.run());
  expect(text).toContain(DRAFT);
  expect(text).toContain("An order can be refunded.");
  expect(text).not.toContain("- Add the button");
});

test("draft_thread: from a message in a thread it is that thread, and it says so", async ({
  ws,
}) => {
  const it = await talked(ws);
  const { messages } = await ws.call("message.list", {
    session_id: it.session,
  });
  const { id: thread_id } = await ws.call("thread.fork", {
    session_id: it.session,
    at_message_id: messages.at(-1)?.id ?? "",
    title: "Only cards",
  });
  await ws.script([{ text: ["Cards need a second look."] }]);
  await ws.call("session.send_message", {
    session_id: it.session,
    thread_id,
    text: "@margo and cards?",
  });
  await ws.quiet(it.session, thread_id);
  await ws.open("projects", "session", it.session, "thread", thread_id);
  const message = it.message("Cards need a second look.");
  await message.hover();
  await message
    .getByRole("button", { name: "Hand off from this message" })
    .click();
  await ws.script([{ text: [DRAFT] }]);
  await expect(it.button(WRITE)).toHaveAccessibleDescription(
    /^From the whole thread, /,
  );
  await it.button(WRITE).click();
  await expect(source(it)).toContainText(
    /wrote this from \d+ messages in .*Only cards/,
  );
  await it.isReady();
  expect(await it.text()).toContain(DRAFT);
});

test("draft_price_changed: with another model nothing is sent before a second click", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  const sent = (await ws.requests()).length;
  // The page shows what was true a moment ago.
  const news = await holdBack(ws.goober, "handoff.draft_price");
  await ws.call("agent.update", { id: it.margo, model: "claude-haiku-5-5" });
  await it.button(WRITE).click();
  await expect(ended(it)).toContainText(
    "What this costs, who pays for it or who gets it has changed since you looked, so nothing was sent. Look at it again.",
  );
  expect((await ws.requests()).length).toBe(sent);
  await news.letThrough();
  await ws.script([{ text: [DRAFT] }]);
  await it.button(ONCE_MORE).click();
  await expect(source(it)).toContainText("wrote this from");
  expect((await ws.requests()).length).toBe(sent + 1);
});

test("draft_ends: every end says why, what it cost and one way on", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  const tries = async (reply: object, words = ONCE_MORE) => {
    await ws.script([reply]);
    await it.button(words).click();
    await expect(it.button(ONCE_MORE)).toBeVisible();
    // Nothing is lost by it.
    expect(await it.text()).toContain(MESSAGE);
  };
  const way = (name: string): Locator =>
    ended(it).getByRole("link", { name, exact: true });

  await tries({ text: ["Half"], stop: "max_tokens" }, WRITE);
  await expect(ended(it)).toContainText(
    /wrote more than one reply can hold, so there is no whole text\..* It cost \$0/,
  );
  await expect(way("Open the conversation")).toBeVisible();
  await tries({ text: [""], stop: "refusal" });
  await expect(ended(it)).toContainText(`${MARGO} declined to write it.`);
  await tries({ text: ["TASKS:\n- One\n- Two"] });
  await expect(ended(it)).toContainText(`${MARGO} wrote only a list of tasks`);
  await tries({ error: { code: "auth" } });
  await expect(ended(it)).toContainText(
    /couldn't write it\. .*key.* It cost nothing\./,
  );
  await expect(way("Models and keys")).toBeVisible();

  await begins(ws, it, ONCE_MORE);
  await it.button("Stop").click();
  await expect(ended(it)).toContainText(
    /was stopped, so there is no text\. It cost \$0\.\d+ at most\./,
  );
  await expect.poll(() => running(ws, it)).toBeNull();
  await expect(it.start).toBeVisible();
});

test("draft_window_gone: nobody pays for what nobody would get", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  await begins(ws, it);
  await ws.page.reload();
  await expect.poll(() => running(ws, it)).toBeNull();
  await it.show();
  await it.fromTop.click();
  await expect(ended(it)).toContainText(
    `The window was closed while ${MARGO} was writing, so there is no text. What it cost counts toward today.`,
  );
  await expect(it.button(ONCE_MORE)).toBeVisible();
  expect(await it.text()).toContain(MESSAGE);

  // The engine goes on when the app is closed, but not with this.
  await begins(ws, it, ONCE_MORE);
  await ws.goober.close();
  await expect.poll(() => running(ws, it)).toBeNull();
  await ws.goober.stopEngine();
  await ws.launch();
  await it.show();
  await it.fromTop.click();
  await expect(ended(it)).toContainText("The window was closed while");
  expect(await it.text()).toContain(MESSAGE);
});

test("draft_is_kept: it is there after a quit, and goes with a message that it can repeat", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  await begins(ws, it);
  await ends(ws);
  await expect(source(it)).toContainText("wrote this from");
  const copies = async () => {
    const { items } = await ws.call("unsent.list", {});
    return items.filter(({ text }) => text.includes(DRAFT.slice(0, 30)));
  };
  await expect.poll(async () => (await copies()).length).toBe(1);
  await ws.restart();
  await it.show();
  await it.fromTop.click();
  await expect(source(it)).toContainText("wrote this from");
  await it.isReady();
  expect(await it.text()).toContain(DRAFT);

  // The first message, and not the one that the page had before.
  const { messages } = await ws.call("message.list", {
    session_id: it.session,
  });
  const id = messages[0]?.id ?? "";
  await ws.call("message.purge", { id });
  await expect(it.at).not.toContainText(DRAFT.slice(0, 30));
  await expect.poll(copies).toEqual([]);
  const words = DRAFT.slice(0, 30);
  await expect.poll(() => filesWith(ws.goober.dir, words)).toEqual([]);
});

test("draft_elsewhere: one that somebody else has asked for is shown, and can be stopped", async ({
  ws,
}) => {
  const it = await onThePage(ws);
  await ws.script([{ text: [DRAFT], open: true }]);
  const theirs = ws.scripted(async (engine) => {
    const session_id = it.session;
    const { value } = (await engine.call("handoff.draft_price", {
      session_id,
    })) as unknown as { value: { offer: HandoffDraftOffer } };
    const { offer } = value;
    return (await engine.call("handoff.draft", {
      session_id,
      agent_id: offer.agent_id,
      shown_provider: offer.provider,
      shown_model: offer.model,
      shown_micro_usd: offer.micro_usd,
      shown_on_plan: offer.on_plan,
      shown_credits: offer.credits,
    })) as unknown as { value: { outcome: string; why?: string } };
  });
  await expect(row(it)).toContainText(
    `${MARGO} is writing a text from the whole conversation, but not for this page.`,
  );
  // This page has its own text, and Start.
  await expect(it.start).toBeVisible();
  await it.button("Stop").click();
  expect((await theirs).value).toMatchObject({
    outcome: "unfinished",
    why: "stopped",
  });
  await expect(it.button(WRITE)).toBeVisible();
  await expect(ended(it)).toHaveCount(0);
});

test("draft_on_a_plan: a plan pays in words, and usage credits only after a yes", async ({
  ws,
}) => {
  const it = await talked(ws);
  const plans = await Plans.begin(ws.goober, ON_MAX);
  await plans.use("claude_plan");
  await ws.call("agent.update", {
    id: it.margo,
    provider: "claude_plan",
    model: "claude-opus-5-5",
  });
  await it.show();
  await it.fromTop.click();
  await expect(row(it)).toContainText("on your Claude plan");
  await plans.tool.reply(DRAFT);
  await it.button(WRITE).click();
  await expect(source(it)).toContainText(
    `${MARGO} wrote this from 6 messages. Your plan paid for it.`,
  );

  // Credits pay from now on, and here nobody can say yes to them.
  const later = (Math.floor(Date.now() / 1_000) + 3 * 3_600) * 1_000;
  await plans.tool.reply(answers("Then the tax.", withCredits(later)));
  await ws.call("session.send_message", {
    session_id: it.session,
    text: "@margo and then?",
  });
  await ws.quiet(it.session);
  await expect(it.at).toContainText(
    `${MARGO} can write this from the whole conversation, but your plan is used up. Send ${MARGO} a message there to use your usage credits, which cost money.`,
  );
  await expect(it.button(/^Ask /)).toHaveCount(0);
  await expect(it.at).not.toContainText("on your Claude plan");
  await it.at.getByRole("link", { name: "Open the conversation" }).click();
  await ws.page.getByRole("textbox", { name: /^Message/ }).fill("Go on.");
  await ws.page.keyboard.press("Enter");
  await plans.tool.reply(answers("Then the total.", withCredits(later)));
  await ws.page.getByRole("button", { name: "Use credits" }).click();
  await ws.quiet(it.session);

  await it.fromTop.click();
  await expect(row(it)).toContainText("on usage credits. Cost unknown");
  await expect(row(it)).toContainText("More was said since.");
  await plans.tool.reply(answers(DRAFT, withCredits(later)));
  await it.button(AGAIN).click();
  await expect(source(it)).toContainText("Goober can't see what it cost.");
});

test("draft_small: large text in a small window, on Paper, with nothing cut off", async ({
  ws,
}) => {
  await toSize(ws, 860, 600);
  await ws.call("settings.set", { key: "look.size", value: 18 });
  await ws.call("settings.set", { key: "look.palette", value: "paper" });
  const it = await onThePage(ws);
  const isFine = async () => {
    const wide = await it.at.evaluate((at) =>
      [...at.querySelectorAll(".handoff-what *")]
        .filter((each) => !each.closest(".unseen, .handoff-text, textarea"))
        .filter(
          (each) =>
            each.getBoundingClientRect().right >
            at.getBoundingClientRect().right,
        )
        .map((each) => each.outerHTML),
    );
    expect(wide).toEqual([]);
    expect(await violations(ws.page)).toEqual([]);
  };
  await isFine();
  await begins(ws, it);
  await isFine();
  await it.button("Stop").click();
  await expect(ended(it)).toBeVisible();
  await isFine();
  await ws.script([{ text: [`${DRAFT}\n\nTASKS:\n- One`] }]);
  await it.button(ONCE_MORE).click();
  await expect(source(it)).toContainText("wrote this from");
  await isFine();
  await expectReachable(ws.page);
});
