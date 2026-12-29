// From a plan document to a coding tool: exactly the version that the user has seen
// goes along, with nothing that waits in it for them, and only after they have said so.
// With stand-ins for the tools, and one for the model.

import type { PlanDocument } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import {
  addDocument,
  creates,
  documentsOf,
  edits,
  fieldOn,
  openPlan,
  press,
  readDocument,
} from "./documents.ts";
import { Handoff } from "./handoff.ts";
import { holdBack } from "./held.ts";
import { addTask, Plan } from "./plan.ts";
import { Run } from "./tools.ts";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const TITLE = "Refunds for the shop";
const TEXT = `# Goal

Somebody in the shop can give money back for an order.

## How it is built

Refunds go through \`src/payments/client.ts\`.
Orders older than 90 days are left out.

## How we know that it works

1. Refund a paid order.
2. Click twice, fast. It is refunded once.
`;
const NEWER = TEXT.replace("90 days", "60 days");
/** More than any window shows at once. */
const steps = (count: number): string =>
  Array.from(
    { length: count },
    (_, at) => `Step ${at + 1} says what is to be done.`,
  ).join("\n\n");
const isBetween = (text: string, said: string) =>
  text.split(/^`{3,}$/m).some((part) => part.trim() === said.trim());

const markOn = (page: Page) =>
  page.getByRole("button", { name: "Mark as read" });
/** What is new in the document, on the page of the check. */
const newOn = (it: Handoff) => it.at.locator(".handoff-new .doc-line");

/** All of a document that the user has read, in the text. It scrolls by itself. */
const readBefore = (it: Handoff) => it.at.locator(".handoff-said[data-read]");
/** So much of it is below what is on the screen. */
const leftBelow = (it: Handoff) =>
  readBefore(it).evaluate(
    ({ scrollHeight, scrollTop, clientHeight }) =>
      scrollHeight - scrollTop - clientHeight,
  );

/** An agent has written a plan after it had read files of the project. */
async function planned(
  ws: Workspace,
  text = TEXT,
): Promise<{ it: Handoff; doc: PlanDocument }> {
  const it = await Handoff.open(ws);
  await ws.call("project.set_agent_reading", { id: it.project, on: true });
  await ws.call("agent.set_plan_documents", { id: it.margo, on: true });
  await says(it, [
    { asks: [{ tool: "list_files", arguments: { path: "" } }] },
    creates(TITLE, text),
    { text: ["It is in the plan."] },
  ]);
  await it.show("plan");
  await expect(it.fromDocument).toBeVisible();
  const [doc] = await documentsOf(ws, it.project);
  if (doc === undefined) throw new Error("nobody wrote one");
  return { it, doc };
}

async function says(it: Handoff, replies: object[]): Promise<void> {
  const { ws, session: session_id } = it;
  await ws.script(replies as never);
  await ws.call("session.send_message", {
    session_id,
    text: "@margo Write it down.",
  });
  await ws.quiet(session_id);
}

const saves = (ws: Workspace, { id }: PlanDocument, on: number, text: string) =>
  ws.call("docs.save", { id, base_version: on, text });

test("document_two_clicks: whoever has read the plan starts it with two more clicks", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const long = `${TEXT}\n${steps(60)}\n`;
  const { it, doc } = await planned(ws, long);
  const desk = new Desk(ws, it.project, it.session);
  // There is one way from here, and it says what goes.
  await expect(it.fromPlan).toHaveCount(0);
  // At the end of the text, which is where somebody gets who reads it.
  await markOn(ws.page).scrollIntoViewIfNeeded();
  await markOn(ws.page).click();
  await it.fromDocument.click();

  // The check is short: they have just read it. So Start is there although the end of
  // the document is not on the screen.
  await it.isReady();
  await expect(it.at).toContainText("You have read this version.");
  await expect(it.start).toBeInViewport();
  await expect(newOn(it)).toHaveCount(0);
  expect(await leftBelow(it)).toBeGreaterThan(500);
  // All of it is there all the same, and it scrolls where it is.
  const shown = await it.text();
  expect(await readBefore(it).textContent()).toBe(`${TITLE}\n\n${long}`);
  await readBefore(it).focus();
  await ws.page.keyboard.press("End");
  await expect.poll(() => leftBelow(it)).toBeLessThan(2);
  await expect(it.start).toBeInViewport();
  await it.start.click();
  await it.hasStarted();
  const run = await it.run();
  const { text } = await it.given(run);
  // It got what was shown, to the letter, and the document is between two fences.
  expect(text).toBe(shown);
  expect(isBetween(text, `${TITLE}\n\n${long}`)).toBe(true);

  // run_remembers_the_document: at the end of the plan, and in the text that it got.
  await desk.shows(
    "Refunds, Session [Plan] | [Claude Code, Coding agent, at work]",
  );
  const built = ws.page.getByRole("region", { name: /^Handed off/ });
  await expect(built).toContainText("The plan document");
  await saves(ws, doc, 1, long.replace("90 days", "60 days"));
  await built.getByRole("link").click();
  const again = ws.page.locator(".handoff-again");
  await expect(again).toContainText("version 1");
  await expect
    .poll(() => again.locator(".handoff-text").textContent())
    .toBe(text);
  await again.getByRole("link", { name: TITLE }).click();
  await expect(ws.page.locator(".doc-text")).toContainText("60 days");
});

test("document_by_keys: the same without the mouse, in a small window with large letters", async ({
  ws,
}) => {
  await toSize(ws, 860, 600);
  await ws.call("settings.set", { key: "look.size", value: 18 });
  await ws.call("settings.set", { key: "look.palette", value: "paper" });
  const { it } = await planned(ws);
  const { keyboard } = ws.page;
  await markOn(ws.page).focus();
  // It counts once the end of the text is on the screen, and that is where it is.
  await expect(markOn(ws.page)).toBeEnabled();
  await keyboard.press("Enter");
  await expect(markOn(ws.page)).toHaveCount(0);
  // It is in the head that stays, so it is there at the end of a long plan too.
  await expect(it.fromDocument).toBeInViewport();
  await it.fromDocument.focus();
  await keyboard.press("Enter");
  await expect(it.heading).toBeFocused();
  // Return, held a moment too long, starts nothing.
  await keyboard.press("Enter");
  await it.is("ready");
  expect(await violations(ws.page)).toEqual([]);
  await expectReachable(ws.page);
  // Even here it is short. Pressed faster than the page is drawn, the key does nothing
  // until the page knows what was on the screen, so those would not count.
  await expect(it.readOn).toBeVisible();
  await it.readOn.focus();
  expect(await it.toEnd(() => keyboard.press("Enter"))).toBeLessThan(4);
  await it.isReady();
  expect(await it.runs()).toEqual([]);
  await it.start.focus();
  await keyboard.press("Enter");
  await it.hasStarted();
  expect((await it.given(await it.run())).text).toContain(TITLE);
});

test("proposal_is_not_in_the_text: what waits for the user is named, and stays out", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const { it, doc } = await planned(ws);
  // The line is the user's from now on, so an agent can only suggest.
  await saves(ws, doc, 1, NEWER);
  await says(it, [
    ...edits(doc.id, 2, { old: "60 days", new: "30 days" }),
    { text: ["I would leave out more."] },
  ]);
  await it.show("plan");
  await it.fromDocument.click();
  await it.is("ready");
  await expect(it.at).toContainText(
    "A suggested change waits in it for you. It isn't part of this.",
  );
  await it.readAll();
  expect(await it.text()).toContain("60 days");
  expect(await it.text()).not.toContain("30 days");

  // Taken, it is another text. Nobody has said yes to that one so far.
  const [waiting] = (await readDocument(ws, doc.id)).proposals;
  await ws.call("docs.take", { proposal_id: waiting?.id ?? "" });
  await expect(it.at).toContainText("version 3");
  await expect(it.at).not.toContainText("waits in it");
  await it.readAll();
  await it.start.click();
  await it.hasStarted();
  expect((await it.given(await it.run())).text).toContain("30 days");
});

test("marks_and_changes_on_the_check_page: Start waits for what the user hasn't seen", async ({
  ws,
}) => {
  await toSize(ws, 860, 600);
  const long = steps(60);
  const { it, doc } = await planned(ws, long);
  await it.fromDocument.click();
  // opened_is_not_read: it was on the screen in the plan, and they have not said that
  // they have read it.
  await it.is("ready");
  await expect(it.at).toContainText("You haven't marked this as read yet.");
  await expect(it.at).toContainText("Written after reading files.");
  await expect(it.start).toHaveCount(0);
  expect(await it.readAll()).toBeGreaterThan(1);
  await expect(it.start).toBeVisible();

  // Read in the plan, and then somebody else changes two places far apart.
  await ws.call("docs.seen", { id: doc.id, version: 1, read_it: true });
  await expect(it.at).toContainText("You have read this version.");
  await saves(
    ws,
    doc,
    1,
    long
      .replace("Step 2 says", "Step 2 no longer says")
      .replace("Step 50 says", "Step 50 no longer says"),
  );
  await expect(it.at).toContainText(
    "2 lines are new and 2 are gone since version 1, which you have read.",
  );
  await expect(newOn(it).filter({ hasText: "no longer" })).toHaveCount(2);
  await expect(it.start).toHaveCount(0);
  // It ends once the last of them was on the screen, and not at the end of the text.
  await it.readAll();
  expect(await readBefore(it).textContent()).toContain("Step 30 says");
  expect(await leftBelow(it)).toBeGreaterThan(500);
  await it.start.click();
  await it.hasStarted();
  expect((await it.given(await it.run())).text).toContain("Step 50 no longer");

  // What was handed off was seen as well: it is the version to compare with.
  await saves(ws, doc, 2, `${long}\n\nOne more.`);
  await it.fromDocument.or(it.fromPlan).click();
  await expect(it.at).toContainText("since version 2, which you handed off");
});

test("edit_the_document_voids_the_check: a click a moment too late starts nothing", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const { it, doc } = await planned(ws);
  await markOn(ws.page).click();
  await it.fromDocument.click();
  await it.isReady();
  // Somebody else saves, and this window hasn't heard of it when Start is pressed.
  const news = await holdBack(ws.goober, "handoff.preview");
  await saves(ws, doc, 1, NEWER);
  await it.start.click();
  await news.isAsked();
  await news.letThrough();
  await expect(it.news).toContainText("Nothing was started.");
  await expect(it.news).toContainText(
    "The plan document has changed. It is version 2 now, and it was version 1.",
  );
  expect(await it.runs()).toEqual([]);
  await expect(newOn(it).filter({ hasText: "60 days" })).toBeVisible();

  // From the page as well, and what was written there is what goes.
  await it.button("Edit the document").click();
  await fieldOn(ws.page).fill(`${NEWER}\nNo gift cards.`);
  await press(ws.page, /^Done$/);
  await expect
    .poll(async () => (await readDocument(ws, doc.id)).document.version)
    .toBe(3);
  await it.fromDocument.click();
  await expect(newOn(it).filter({ hasText: "No gift cards." })).toBeVisible();
  await it.readAll();
  await it.start.click();
  await it.hasStarted();
  expect((await it.given(await it.run())).text).toContain("No gift cards.");
});

test("source_chosen_by_the_user_only: a plan document is offered first, and never there by itself", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const { it, doc } = await planned(ws);
  await addTask(ws, it.project, it.session, "Add a refund button");
  await expect(new Plan(ws.page).tasks).toHaveCount(1);
  // From the conversation nobody has chosen one, even when they have read it.
  await markOn(ws.page).click();
  await it.show("main");
  await it.fromTop.click();
  const none =
    "It gets only the tasks and what is decided in the plan, and not the plan document.";
  await expect(it.at).toContainText(`None. ${none}`);
  await it.confirms(1);
  await expect(it.at).toContainText(none);
  expect(await it.text()).not.toContain(TITLE);
  await expect(
    it.at.getByRole("button", { name: /document|^Ask |^Write it/ }),
  ).toHaveText([
    "Use the plan document",
    /^Ask .Margo. to write the background$/,
    "Write it yourself",
  ]);

  await it.button("Use the plan document").click();
  await expect(it.at).toContainText("You have read this version.");
  await expect.poll(() => it.text()).toContain(TITLE);
  // It is there after the page was loaded again, and what the user takes out is out.
  await ws.page.reload();
  await it.show("main");
  await it.fromTop.click();
  await it.is("ready");
  await expect(it.at).toContainText("You have read this version.");
  await it.button("Go on without it").click();
  await expect(it.at).toContainText(none);
  await expect.poll(() => it.text()).not.toContain(TITLE);

  // What they have written themselves waits while a document goes along.
  await it.button("Write it yourself").click();
  await it.at.getByRole("textbox", { name: "Background" }).fill("Mine.");
  await it.button("Done writing").click();
  await expect.poll(() => it.text()).toContain("Mine.");
  await it.button("Back to the plan").click();
  await it.fromDocument.click();
  await expect.poll(() => it.text()).toContain(TITLE);
  expect(await it.text()).not.toContain("Mine.");
  await it.button("Go on without it").click();
  await expect.poll(() => it.text()).toContain("Mine.");
  expect(await it.text()).not.toContain(TITLE);

  // With several it is the one that is open, or the one that they choose by its name.
  await it.button("Back to the plan").click();
  await addDocument(ws, it.session, "The rollout", "One shop at a time.");
  await expect(it.fromDocument).toHaveCount(0);
  await expect(it.fromPlan).toBeVisible();
  await openPlan(ws, it.session, "doc", doc.id);
  await expect(it.fromDocument).toBeVisible();
});

test("document_of_several: each goes by its name, and one that is empty is not among them", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  await addDocument(ws, it.session, "Refunds", TEXT);
  const other = await addDocument(
    ws,
    it.session,
    "The rollout",
    "One shop at a time.",
  );
  await addDocument(ws, it.session, "Later", "");
  await addTask(ws, it.project, it.session, "Add a refund button");
  await openPlan(ws, it.session);
  await it.fromPlan.click();
  await it.is("open_tasks");
  await it.button("Use a plan document").click();
  const menu = ws.page.getByRole("menu");
  await expect(menu.getByRole("menuitem")).toHaveText([
    /^.Refunds.\s*$/,
    /^.The rollout.\s*$/,
  ]);
  await menu.getByRole("menuitem", { name: "The rollout" }).click();
  await expect(it.at).toContainText("The rollout, version 1.");
  await it.confirms(1);
  // The user wrote it, so there is nothing to mark as read.
  await expect(it.at).toContainText("The last change in it is yours.");
  await it.readAll();
  const text = await it.text();
  expect(text).toContain("One shop at a time.");
  expect(text).toContain("Add a refund button");
  expect(text).not.toContain("give money back");

  // It was deleted meanwhile. The page says so, and there is a way on.
  await ws.call("docs.archive", { id: other.id });
  await it.is("refused");
  await it.bar.getByRole("button", { name: "Go on without it" }).click();
  await it.isReady();
  expect(await it.text()).not.toContain("One shop at a time.");
});

test("document_too_long: it says so with the size, and cuts nothing off", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  // As long as one can be. With Goober's own lines it is more than a tool can get.
  await addDocument(ws, it.session, "Everything", "All of it. ".repeat(5_950));
  await openPlan(ws, it.session);
  await it.fromDocument.click();
  await it.is("refused");
  await expect(it.news).toContainText(/more than a coding tool can be started/);
  await expect(it.start).toHaveCount(0);
  await it.bar.getByRole("button", { name: "Edit the document" }).click();
  await expect(fieldOn(ws.page)).toBeFocused();
  await fieldOn(ws.page).fill("Only what counts.");
  await press(ws.page, /^Done$/);
  await it.fromDocument.click();
  await it.readAll();
  expect(await it.text()).toContain("Only what counts.");
});

test("plan_says_what_is_at_work: the top of the plan and the tab never disagree", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const { it } = await planned(ws);
  await addTask(ws, it.project, it.session, "Add a refund button");
  await expect(new Plan(ws.page).tasks).toHaveCount(1);
  await markOn(ws.page).click();
  await it.fromDocument.click();
  const run = await it.confirmAndStart(1);
  const tool = await new Run(ws, run).ready();
  const desk = new Desk(ws, it.project, it.session);

  await tool.works();
  await expect(it.atWork).toHaveText(
    /^Claude Code is working on 1 task, since \d+:\d\d.[AP]M\. Show Claude Code$/,
  );
  // Handing it off is not what comes next now, and it is still possible.
  await expect(it.fromDocument).toHaveCount(0);
  await expect(it.fromPlan).toHaveText("Hand off again");
  await expect(it.fromPlan).not.toHaveClass(/button-main/);
  await expect(ws.page.locator(".plan .button-main")).toHaveCount(0);

  await tool.asks();
  await expect(it.atWork).toContainText("Claude Code is asking you something.");
  await expect(desk.tab("Claude Code")).toHaveAccessibleName(/ask|wait/i);
  await tool.answered();
  await expect(it.atWork).toContainText("is working on 1 task");
  await tool.fire("Stop");
  await expect(it.atWork).toContainText("says that it is done");

  // It leads to the tab, with the keyboard in it.
  await it.atWork.getByRole("button", { name: "Show Claude Code" }).click();
  await expect(ws.page.locator(".xterm-helper-textarea:focus")).toHaveCount(1);

  await tool.ends();
  await expect(it.atWork).toHaveCount(0);
  await expect(it.fromDocument).toBeVisible();
  await expect(it.fromDocument).toHaveClass(/button-main/);
});
