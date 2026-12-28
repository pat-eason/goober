// What has changed in a plan document: what is new since the user last read it, what
// somebody else would like to change, every version there was, and where it can go.

import type { PlanDocument, Session } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import {
  addDocument,
  creates,
  docsOn,
  documentsOf,
  edits,
  fieldOn,
  openPlan,
  press,
  readDocument,
  rowsOn,
  textOn,
  textsOf,
  versionsOf,
} from "./documents.ts";
import { holdBack } from "./held.ts";
import { toastOn } from "./waiting.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const PLAN = "# Goal\n\nTry again three times.\n\nWait one second.\n";

const newsOn = (page: Page) => page.locator("[data-news]");
const suggestionsOn = (page: Page) => page.locator("[data-suggestion]");
const versionsOn = (page: Page) => page.locator(".doc-versions");
const markOn = (page: Page) =>
  page.getByRole("button", { name: "Mark as read" });
/** Only what isn't the same in both texts, as somebody reads it. */
const linesOf = async (page: Page, within: string): Promise<string[]> =>
  (
    await page
      .locator(`${within} :is(.doc-whose, .doc-line:not([data-kind="line"]))`)
      .allInnerTexts()
  ).map((line) => line.replaceAll(/[\u2068\u2069]/g, "").replace(/\n/g, ""));

/** Margo has written a plan of these words in a session of her own. */
async function planned(ws: Workspace, text = PLAN) {
  const { margo, project } = await ws.talk();
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Retries",
    agents: [margo],
  });
  await ws.call("agent.set_plan_documents", { id: margo, on: true });
  await said(ws, session, creates("Retries", text));
  const [document] = await documentsOf(ws, project);
  if (!document) throw new Error("no document");
  return { margo, project, session, id: document.id };
}

/** Somebody says something, and what is scripted answers it. */
async function said(
  ws: Workspace,
  session_id: string,
  ...replies: object[]
): Promise<void> {
  await ws.script([...replies, { text: ["Done."] }]);
  await ws.call("session.send_message", { session_id, text: "Go on." });
  await ws.quiet(session_id);
}

/** Another client saves this as the user. */
async function saves(
  ws: Workspace,
  id: string,
  change: (text: string) => string,
): Promise<PlanDocument> {
  const { document, text } = await readDocument(ws, id);
  if (text === "purged") throw new Error("it is gone");
  return ws.call("docs.save", {
    id,
    base_version: document.version,
    text: change(text.text),
  });
}

const documentBy = async (ws: Workspace, id: string): Promise<PlanDocument> =>
  (await readDocument(ws, id)).document;

test("changed_since_you_looked: what is new is said since the version that was read", async ({
  ws,
}) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  await openPlan(ws, session);
  // All of it is new. It is the text itself, and the button is where that ends.
  await expect(textOn(page)).toContainText("Try again three times.");
  await expect(newsOn(page)).toHaveCount(0);
  await expect.poll(async () => (await documentBy(ws, id)).seen).toBe(1);
  expect((await documentBy(ws, id)).read).toBeNull();
  await markOn(page).click();
  await expect(markOn(page)).toHaveCount(0);
  // The button is gone, and the keyboard is still at the plan.
  await expect(docsOn(page)).toBeFocused();
  expect((await documentBy(ws, id)).read).toBe(1);

  // What the user writes is no news to them.
  await saves(ws, id, (text) => text.replace("three", "four"));
  await expect(textOn(page)).toContainText("four times");
  await expect(newsOn(page)).toHaveCount(0);
  await said(
    ws,
    session,
    ...edits(id, 2, { old: "Wait one second.", new: "Wait two seconds." }),
  );
  await expect(newsOn(page)).toContainText("New since version 1");
  await expect(newsOn(page)).toContainText("2 new lines, 2 lines gone");
  // Not since the version before it, or the first line would not be here.
  expect(await linesOf(page, "[data-news]")).toEqual([
    "Gone, written by Margo",
    "\u2212Try again three times.",
    "New, by you",
    "+Try again four times.",
    "Gone, written by Margo",
    "\u2212Wait one second.",
    "New, by Margo",
    "+Wait two seconds.",
  ]);
  // In a line that is mostly the same, what isn't is marked.
  await expect(newsOn(page).locator("mark")).toHaveText(["three", "four"]);

  // One that comes while the user clicks is still new after that.
  const news = await holdBack(
    ws.goober,
    "docs.get",
    "docs.list",
    "docs.history",
  );
  await ws.call("docs.save", {
    id,
    base_version: 3,
    text: `${PLAN}\nThen tell support.\n`,
  });
  await markOn(page).click();
  await news.letThrough();
  await expect(textOn(page)).toContainText("Then tell support.");
  expect(await documentBy(ws, id)).toMatchObject({ version: 4, read: 3 });
});

test("changed_since_you_looked: whoever hasn't got to the end can't have read it", async ({
  ws,
}) => {
  const lines = Array.from({ length: 80 }, (_, at) => `Line ${at + 1}.\n\n`);
  const { session, id } = await planned(ws, lines.join(""));
  const { page } = ws;
  await openPlan(ws, session);
  await expect(textOn(page)).toContainText("Line 1.");
  const isOff = expect(markOn(page)).toHaveAttribute("aria-disabled", "true");
  await isOff;
  // Also when something else than a mouse presses it.
  await markOn(page).dispatchEvent("click");
  expect((await documentBy(ws, id)).read).toBeNull();
  // The head stays. It has an edge as soon as the text goes under it.
  const edge = () =>
    page
      .locator(".doc-head")
      .evaluate((head) => getComputedStyle(head, "::after").content);
  expect(await edge()).toBe("none");
  await textOn(page).getByText("Line 80.").scrollIntoViewIfNeeded();
  await expect.poll(edge).toBe('""');
  await page.mouse.move(700, 500);
  await page.mouse.wheel(0, 2_000);
  await expect(markOn(page)).not.toHaveAttribute("aria-disabled");
  await markOn(page).click();
  await expect(markOn(page)).toHaveCount(0);
  expect((await documentBy(ws, id)).read).toBe(1);

  // The same with a long comparison. The keyboard gets to its end as well.
  await said(
    ws,
    session,
    ...edits(
      id,
      1,
      ...Array.from({ length: 19 }, (_, at) => ({
        old: `Line ${at * 4 + 3}.`,
        new: `Another line ${at * 4 + 3}.`,
      })),
    ),
  );
  await expect(newsOn(page)).toContainText("19 new lines, 19 lines gone");
  await page.locator(".plan").evaluate((plan) => plan.scrollTo(0, 0));
  await page.reload();
  await openPlan(ws, session);
  await expect(newsOn(page)).toContainText("19 new lines, 19 lines gone");
  await expect(markOn(page)).toHaveAttribute("aria-disabled", "true");
  await page.getByRole("button", { name: "New since version 1" }).focus();
  await page.keyboard.press("Tab");
  await expect(markOn(page)).toBeFocused();
  await expect(markOn(page)).not.toHaveAttribute("aria-disabled");
  await page.keyboard.press("Enter");
  await expect(newsOn(page)).toHaveCount(0);
  expect((await documentBy(ws, id)).read).toBe(2);
});

test("changed_since_you_looked: a change is taken back, and that too", async ({
  ws,
}) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  await openPlan(ws, session);
  await markOn(page).click();
  await expect(markOn(page)).toHaveCount(0);
  await said(
    ws,
    session,
    ...edits(id, 1, { old: "Wait one second.\n", new: "" }),
  );
  await expect(newsOn(page)).toContainText("Gone, written by Margo");
  await press(page, "Take this back");
  await expect(textOn(page)).toContainText("Wait one second.");
  await expect(toastOn(page)).toContainText(
    "The text of version 1 is back. That is version 3 now.",
  );
  const [first, changed, back] = await textsOf(ws, id);
  expect([first, back]).toEqual([PLAN, PLAN]);
  expect(changed).not.toContain("Wait");
  await expect(newsOn(page)).toContainText(
    "The text is the same as in version 1.",
  );
  await toastOn(page).getByRole("button", { name: "Undo" }).click();
  await expect(textOn(page)).not.toContainText("Wait one second.");
  expect((await textsOf(ws, id)).at(-1)).toBe(changed);
});

test("whoever never said that they read any sees what came after the first version", async ({
  ws,
}) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  await said(
    ws,
    session,
    ...edits(id, 1, { old: "Wait one second.", new: "Wait two seconds." }),
  );
  await openPlan(ws, session);
  await expect(newsOn(page)).toContainText("Changed since the first version");
  expect(await linesOf(page, "[data-news]")).toEqual([
    "Gone, written by Margo",
    "\u2212Wait one second.",
    "New, by Margo",
    "+Wait two seconds.",
  ]);
  // All of it is new to them, so it is read at the end of the text and not here.
  await expect(newsOn(page).getByRole("button")).toHaveText([
    "Changed since the first version",
    "Take this back",
  ]);
  await markOn(page).click();
  await expect(newsOn(page)).toHaveCount(0);
  expect((await documentBy(ws, id)).read).toBe(2);
});

test("agent_change_shown_and_proposals: one is taken, another is left", async ({
  ws,
}) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  await openPlan(ws, session);
  await markOn(page).click();
  await expect(markOn(page)).toHaveCount(0);
  await saves(ws, id, (text) => text.replace("three", "four"));
  // It changes what is its own at once, and what is the user's never by itself.
  await said(
    ws,
    session,
    ...edits(id, 2, { old: "Wait one second.", new: "Wait two seconds." }),
  );
  await said(
    ws,
    session,
    ...edits(id, 3, { old: "four times", new: "five times" }),
  );
  await expect(textOn(page)).toContainText("Wait two seconds.");
  await expect(textOn(page)).toContainText("four times");
  await expect(docsOn(page)).toContainText("1 suggested change");
  const one = suggestionsOn(page);
  // Whoever reads far below gets there from what stays at the top.
  await press(page, "1 suggested change");
  await expect(one).toBeFocused();
  await expect(one).toContainText("suggests a change");
  await expect(one).toContainText(
    "It touches what you wrote, so nothing changes until you take it.",
  );
  await expect(one.locator('.doc-line[data-kind="removed"]')).toContainText(
    "Would be gone: Try again four times.",
  );
  await expect(one.locator('.doc-line[data-kind="added"]')).toContainText(
    "Would be new: Try again five times.",
  );
  await expect(one.locator("mark")).toHaveText(["four", "five"]);

  await one.getByRole("button", { name: "Take it" }).click();
  await expect(one).toHaveCount(0);
  await expect(textOn(page)).toContainText("five times");
  await expect(docsOn(page)).toBeFocused();
  expect(await documentBy(ws, id)).toMatchObject({
    version: 4,
    waiting: 0,
    written_by: { kind: "agent" },
  });
  // Whose words they are is still said, and who let them in.
  await expect(newsOn(page)).toContainText("New, by Margo, taken by you");
  // Nothing that was taken by mistake is lost.
  await expect(toastOn(page)).toContainText(
    "Taken. The text is version 4 now.",
  );
  await toastOn(page).getByRole("button", { name: "Undo" }).click();
  await expect(textOn(page)).toContainText("four times");

  await said(
    ws,
    session,
    ...edits(id, 5, { old: "four times", new: "nine times" }),
  );
  await one.getByRole("button", { name: "Leave it" }).click();
  await expect(one).toHaveCount(0);
  expect(await documentBy(ws, id)).toMatchObject({ version: 5, waiting: 0 });
  await expect(textOn(page)).toContainText("four times");
});

test("agent_change_shown_and_proposals: one that doesn't fit any more says so, and changes nothing", async ({
  ws,
}) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  await saves(ws, id, (text) => text.replace("three", "four"));
  await said(
    ws,
    session,
    ...edits(id, 2, { old: "four times", new: "five times" }),
  );
  await openPlan(ws, session);
  const one = suggestionsOn(page);
  const take = one.getByRole("button", { name: "Take it" });
  await expect(take).toBeVisible();
  // The user has changed that line somewhere else, and this page doesn't know yet.
  const news = await holdBack(ws.goober, "docs.get", "docs.list");
  await ws.call("docs.save", {
    id,
    base_version: 2,
    text: "Try again for an hour.\n",
  });
  await take.click();
  await news.letThrough();
  await expect(toastOn(page)).toContainText(
    "The text has changed since, so this doesn't fit any more.",
  );
  await expect(one).toHaveCount(0);
  await expect(textOn(page)).toHaveText("Try again for an hour.");
  expect((await documentBy(ws, id)).version).toBe(3);

  // One that is known to have no place is there to be left, and not to be taken.
  await said(ws, session, ...edits(id, 3, { old: "hour", new: "day" }));
  await expect(take).toBeVisible();
  await saves(ws, id, () => "Try again for a week.\n");
  await expect(one).toContainText("this doesn't fit any more");
  await expect(take).toHaveCount(0);
  await one.getByRole("button", { name: "Leave it" }).click();
  await expect(one).toHaveCount(0);
});

test("what somebody suggests is text and nothing else, also beside a line that hides something", async ({
  ws,
}) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  // The user's own text stays to the letter, with what nobody sees in it.
  await saves(ws, id, (text) =>
    text.replace("three", "\u202ethree").replace("one second", "a second"),
  );
  await said(
    ws,
    session,
    ...edits(id, 2, {
      old: "a second.",
      new: "<img src=x onerror=alert(1)> [here](https://example.com/).",
    }),
  );
  await openPlan(ws, session);
  const one = suggestionsOn(page);
  await expect(one).toContainText("Try again <U+202E>three times.");
  await expect(one.locator('.doc-line[data-kind="added"]')).toContainText(
    "Wait <img src=x onerror=alert(1)> [here](https://example.com/).",
  );
  await expect(newsOn(page).or(one).locator("img, a")).toHaveCount(0);
  await one.getByRole("button", { name: "Take it" }).click();
  await expect(one).toHaveCount(0);
  await expect(textOn(page).locator("img")).toHaveCount(0);
  expect((await documentBy(ws, id)).version).toBe(3);
});

test("every version can be looked at, and be the text again", async ({
  ws,
}) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  await openPlan(ws, session);
  // With one there is nothing to look back to.
  await expect(textOn(page)).toContainText("three times");
  await expect(versionsOn(page)).toHaveCount(0);
  // What is written in one go is one line, however often it was saved.
  await saves(ws, id, (text) => text.replace("three", "four"));
  await saves(ws, id, (text) => text.replace("four", "five"));
  await said(ws, session, ...edits(id, 3, { append: "Then tell support.\n" }));
  await versionsOn(page).getByRole("button", { name: "Versions 4" }).click();
  const rows = versionsOn(page).locator("[data-version]");
  await expect(rows).toHaveText([
    /^Version 4 by \u2068?Margo\u2069?, .*the text above$/,
    /^Versions 2 to 3 by you, /,
    /^Version 1 by \u2068?Margo\u2069?, /,
  ]);
  await rows.nth(1).getByRole("button").click();
  await expect(rows.nth(1)).toContainText("Try again five times.");
  expect(await linesOf(page, '[data-version="3"]')).toEqual([
    "Gone, written by Margo",
    "\u2212Try again three times.",
    "New, by you",
    "+Try again five times.",
  ]);
  // Each of them is there all the same, or a text could be nowhere to be found.
  const each = rows.nth(1).getByRole("button", { name: "Show each version" });
  await each.click();
  const parts = rows.nth(1).locator("[data-version]");
  await expect(parts).toHaveText([
    /^Version 3 by you, /,
    /^Version 2 by you, /,
  ]);
  await parts.nth(1).getByRole("button").click();
  await expect(parts.nth(1)).toContainText("+Try again four times.");
  await expect(
    parts.nth(1).getByRole("button", { name: "Go back to this version" }),
  ).toBeVisible();
  await each.click();
  await expect(parts).toHaveCount(0);
  await rows.nth(2).getByRole("button").click();
  await expect(rows.nth(2)).toContainText("It began with this.");
  await rows
    .nth(2)
    .getByRole("button", { name: "Go back to this version" })
    .click();
  await expect(textOn(page)).toContainText("three times");
  await expect(textOn(page)).not.toContainText("Then tell support.");
  await expect(rows.first()).toContainText("back to version 1");
  expect(
    (await versionsOf(ws, id)).map(({ restored_from }) => restored_from),
  ).toEqual([null, null, null, null, 1]);
  expect(await violations(page)).toEqual([]);
});

test("documents_in_project_list_and_purge: moved, put away and deleted for good", async ({
  ws,
}) => {
  const { session, project, id } = await planned(ws);
  const { page } = ws;
  const other: Session = await ws.call("session.create", {
    project_id: project,
    title: "Rollout",
  });
  const { id: second } = await addDocument(ws, other.id, "Weeks", "One.\n");
  await openPlan(ws, session);
  const more = (name: string) =>
    page.getByRole("button", {
      name: new RegExp(`More for the plan.*${name}`),
    });
  const choose = async (name: string, what: string) => {
    await more(name).click();
    await page.getByRole("menuitem", { name: what }).click();
  };

  // To the plan of another session, and back again.
  await choose("Retries", "Move to...");
  await page.getByRole("menuitem", { name: "Rollout" }).click();
  await expect(toastOn(page)).toContainText("is in the plan of");
  expect((await documentBy(ws, id)).plan_session_id).toBe(other.id);
  await expect(textOn(page)).toHaveCount(0);
  await toastOn(page).getByRole("button", { name: "Undo" }).click();
  await expect(textOn(page)).toContainText("three times");
  expect((await documentBy(ws, id)).plan_session_id).toBe(session);

  // All that the project has, by its sessions.
  await press(page, "Everything in this project");
  const groups = page.locator(".plan-group");
  await expect(groups).toHaveCount(2);
  await expect(groups.nth(0)).toContainText("Retries");
  await expect(groups.nth(1)).toContainText("Weeks");
  await choose("Weeks", "Archive");
  await expect(toastOn(page)).toContainText("is in the archive.");
  await expect(groups).toHaveCount(1);
  expect((await documentBy(ws, second)).state).toBe("archived");
  await toastOn(page).getByRole("button", { name: "Undo" }).click();
  await expect(groups).toHaveCount(2);
  await openPlan(ws, session);

  // The archive is below, and one that is in there can be read and taken out.
  await choose("Retries", "Archive");
  await expect(textOn(page)).toHaveCount(0);
  await page.getByRole("button", { name: /^Back to/ }).click();
  const empty = page.getByRole("region", { name: "Plan document" });
  await expect(empty).toContainText(
    "What was written down is in the archive, below.",
  );
  await expect(empty).not.toContainText("Nothing is written down yet.");
  await press(page, "Everything in this project");
  const archive = page.locator(".doc-archive");
  await archive.getByRole("button", { name: "In the archive 1" }).click();
  await archive.getByRole("link").click();
  await expect(textOn(page)).toContainText("three times");
  await expect(page.getByRole("button", { name: /^Edit/ })).toHaveCount(0);
  await press(page, "Take out of the archive");
  await expect(page.getByRole("button", { name: /^Edit/ })).toBeVisible();
  expect((await documentBy(ws, id)).state).toBe("active");

  // Nothing goes for good before the user knows what does, and what stays.
  await saves(ws, id, (text) => text.replace("three", "four"));
  await choose("Retries", "Delete for good...");
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("Its text goes with all 2 versions");
  await expect(dialog).toContainText(
    "What was said about it in the conversation stays",
  );
  await expect(dialog).toContainText("text already sent to a provider");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(textOn(page)).toContainText("four times");
  await choose("Retries", "Delete for good...");
  await dialog.getByRole("button", { name: "Delete for good" }).click();
  await expect(
    page.getByText("This document isn't there any more."),
  ).toBeVisible();
  await expect(toastOn(page)).toContainText("Deleted for good");
  expect((await documentsOf(ws, project)).map(({ id }) => id)).toEqual([
    second,
  ]);
});

test("a line says what is new to whoever hasn't looked", async ({ ws }) => {
  const { session, id } = await planned(ws);
  const { page } = ws;
  await addDocument(ws, session, "Weeks", "One.\n");
  await openPlan(ws, session);
  await expect(rowsOn(page).nth(0)).toContainText("New");
  // Nobody has to be told what they wrote.
  await expect(rowsOn(page).nth(1).locator("[data-news]")).toHaveCount(0);
  await rowsOn(page).nth(0).getByRole("link").click();
  await expect.poll(async () => (await documentBy(ws, id)).seen).toBe(1);
  await press(page, "Back to the plan");
  await expect(rowsOn(page).nth(0).locator("[data-news]")).toHaveCount(0);
  await said(
    ws,
    session,
    ...edits(id, 1, { old: "Wait one second.", new: "Wait." }),
  );
  await expect(rowsOn(page).nth(0)).toContainText("Changed since you looked");
});

test("what has changed is reachable with keys, and is nothing that waits in amber", async ({
  ws,
}) => {
  const { session, project, id } = await planned(ws);
  const { page } = ws;
  const desk = new Desk(ws, project, session);
  await openPlan(ws, session);
  await desk.moveTo("To the right of this pane");
  await saves(ws, id, (text) => text.replace("three", "four"));
  await said(
    ws,
    session,
    ...edits(id, 2, { old: "Wait one second.", new: "Wait two seconds." }),
  );
  await said(
    ws,
    session,
    ...edits(id, 3, { old: "four times", new: "five times" }),
  );
  await expect(suggestionsOn(page)).toBeVisible();
  await expect(newsOn(page)).toBeVisible();
  const waiting = page.locator(".plan [data-waiting], .tab [data-waiting]");
  for (const palette of ["charcoal", "paper", "high_contrast"] as const) {
    await ws.call("settings.set", { key: "look.palette", value: palette });
    await expect(page.locator("html")).toHaveAttribute("data-palette", palette);
    await expect(waiting).toHaveCount(0);
    expect(await violations(page)).toEqual([]);
  }
  await toSize(ws, 860, 600);
  await ws.call("settings.set", { key: "look.size", value: 18 });
  expect(await violations(page)).toEqual([]);

  await suggestionsOn(page).getByRole("button", { name: "Take it" }).focus();
  await page.keyboard.press("Enter");
  await expect(suggestionsOn(page)).toHaveCount(0);
  await expect(docsOn(page)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(
    page.getByRole("button", { name: "See what is new" }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(newsOn(page)).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Enter");
  await expect(fieldOn(page)).toBeFocused();
  await expect(fieldOn(page)).toHaveValue(/five times[\s\S]*two seconds/);
});
