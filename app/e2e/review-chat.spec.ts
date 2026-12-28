// Comments on a change that go to an agent in the session: what the user sees
// before, the thread that begins with them, and where they stand after that. A
// stand-in answers for the provider.

import type { Page } from "@playwright/test";
import { changeOf, toggle } from "./drawer.ts";
import {
  type Change,
  cardWith,
  changeOfTwo,
  commentsIn,
  Hands,
  lineWith,
  listIn,
  lookIn,
  numberOf,
  panelOf,
  send,
  wordsOf,
} from "./reviews.ts";
import { installTool } from "./tools.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const FIRST = "What if there is no count?";
const SECOND = "Round this. It is money.";
/** Names of agents stand between two characters that can't be seen. */
const plain = (words: string) => words.replaceAll(/[\u2068\u2069]/g, "");

/** A change to read, in a session with an agent who can answer. */
async function read(ws: Workspace, key = true): Promise<Change> {
  const change = await changeOfTwo(ws);
  await installTool(ws);
  if (key) await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await toSize(ws, 1440, 900);
  await toggle(change.desk);
  await changeOf(change.desk.page, "cart.ts").click();
  await expect(
    lineWith(panelOf(change.desk.page, "cart.ts"), "item.count"),
  ).toBeVisible();
  return change;
}

async function writeTwo(page: Page, hands = new Hands(page)): Promise<Hands> {
  const cart = panelOf(page, "cart.ts");
  await hands.click(numberOf(cart, "item.count"));
  await hands.write(FIRST);
  await hands.click(numberOf(cart, "return sum"));
  await hands.write(SECOND);
  return hands;
}

const statesIn = async (ws: Workspace, folder: string) =>
  (await commentsIn(ws, folder)).map(({ state }) => state);

/** The threads of a session, and what was said in the last one. */
async function lastThread(ws: Workspace, session_id: string) {
  const { items } = await ws.call("thread.list", { session_id });
  const thread = items.at(-1);
  if (thread === undefined) throw new Error("there is no thread");
  const { messages } = await ws.quiet(session_id, thread.id);
  return { thread, messages };
}

test("review_flow_chat: an agent answers in a thread that begins with what was shown", async ({
  ws,
}) => {
  const { desk, folder } = await read(ws);
  const { page, session } = desk;
  const hands = await writeTwo(page);
  await hands.click(
    page.getByRole("button", { name: "Send 2 comments", exact: true }),
  );
  const look = lookIn(page);
  // The coding tool is meant, as long as nobody chooses somebody else.
  await expect(look).toHaveAccessibleName("Send 2 comments to Claude Code");
  await hands.click(look.getByRole("radio", { name: /Margo/ }));
  await expect
    .poll(async () => plain(await look.locator("h2").innerText()))
    .toBe("Send 2 comments to Margo");
  const says = look.locator(".send-says");
  await expect(says).toContainText(
    "This goes to Anthropic, with what was said",
  );
  await expect(says).toContainText("“Review of ");
  expect(await look.innerText()).not.toContain("$");
  await expect(look.getByRole("button", { name: /^Copy/ })).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  const shown = await wordsOf(look);
  expect(shown).toContain(FIRST);
  expect((await ws.requests()).length).toBe(0);

  await ws.script([{ text: ["Then it is"], open: true }]);
  await expect(
    look.getByRole("button", { name: "Send", exact: true }),
  ).toHaveAttribute("data-ready", "true");
  await hands.click(look.getByRole("button", { name: "Send", exact: true }));
  await expect(look).toHaveCount(0);
  expect(hands.clicks).toBe(5);
  await expect
    .poll(async () => plain(await desk.toast.innerText()))
    .toContain("Sent to Margo.");
  await expect.poll(() => statesIn(ws, folder)).toEqual(["sent", "sent"]);
  await expect(cardWith(page, FIRST)).toContainText(/Sent to .?Margo/);

  // The user stays with the change, and the way to the thread is one click away.
  await expect(page.locator(".thread")).toHaveCount(0);
  await listIn(page).getByRole("button", { name: "Open thread" }).click();
  const thread = page.locator(".thread");
  await expect(thread).toBeVisible();
  const first = thread.locator("[data-message][data-author=user]").last();
  await expect(first.locator(".as-written")).toBeVisible();
  expect(await first.locator(".as-written").innerText()).toBe(shown);

  await ws.more({ text: [" NaN."] });
  const { thread: made, messages } = await lastThread(ws, session);
  expect(messages.map(({ author }) => author)).toEqual(["user", "agent"]);
  expect(messages[0]?.body).toEqual({ text: shown });
  expect(made.title).toMatchObject({ text: /^Review of / });
  await expect
    .poll(() => statesIn(ws, folder))
    .toEqual(["answered", "answered"]);
  expect((await ws.requests()).length).toBe(1);

  // Only the user says that it is done.
  await desk.tab("cart.ts").click();
  const card = cardWith(page, FIRST);
  await expect(card).toContainText(/Margo.? has answered/);
  expect(await violations(page)).toEqual([]);
  await card.getByRole("button", { name: "Done" }).click();
  await expect(card.locator(".comment-state")).toHaveText("Done");
  await expect.poll(() => statesIn(ws, folder)).toEqual(["done", "answered"]);
});

test("review_flow_chat: with the keys alone", async ({ ws }) => {
  const { desk, folder } = await read(ws);
  const { page } = desk;
  await writeTwo(page);
  // Out of the field and to the lines, where S sends.
  await desk.press("Escape");
  await desk.press("s");
  const look = lookIn(page);
  // It opens on the button. The choice comes after the last one.
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toHaveAttribute("data-ready", "true");
  await expect(button).toBeFocused();
  await desk.press("Tab");
  await desk.press("Tab");
  await expect(look.getByRole("radio", { name: /Claude Code/ })).toBeFocused();
  await desk.press("ArrowDown");
  await expect(look.getByRole("radio", { name: /Margo/ })).toBeChecked();
  await expect(look.locator(".send-says")).toContainText("Anthropic");
  // And back the same way.
  await desk.press("Shift+Tab");
  await desk.press("Shift+Tab");
  await expect(button).toBeFocused();
  await ws.script([{ text: ["Yes."] }]);
  await expect(button).toHaveAttribute("data-ready", "true");
  await desk.press("Enter");
  await expect(look).toHaveCount(0);
  await expect
    .poll(() => statesIn(ws, folder))
    .toEqual(["answered", "answered"]);
});

test("review_chat_needs: what is missing is said before, and the comments stay", async ({
  ws,
}) => {
  const { desk, folder } = await read(ws, false);
  const { page } = desk;
  await writeTwo(page);
  await page
    .getByRole("button", { name: "Send 2 comments", exact: true })
    .click();
  const look = lookIn(page);
  await look.getByRole("radio", { name: /Margo/ }).click();
  await expect(look.locator(".send-need")).toContainText(
    "has no key to answer with. Add one for Anthropic.",
  );
  await expect(
    look.getByRole("button", { name: "Send", exact: true }),
  ).toHaveAttribute("aria-disabled", "true");
  expect(await violations(page)).toEqual([]);
  await look.getByRole("link", { name: "Add a key" }).click();
  await expect(look).toHaveCount(0);
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await page
    .getByRole("main")
    .getByRole("link", { name: /^Back to .*Payment step/ })
    .click();
  // They are where they were, and now they can go.
  expect(await statesIn(ws, folder)).toEqual(["draft", "draft"]);
  await page
    .getByRole("button", { name: "Send 2 comments", exact: true })
    .click();
  await look.getByRole("radio", { name: /Margo/ }).click();
  await expect(
    look.getByRole("button", { name: "Send", exact: true }),
  ).toHaveAttribute("data-ready", "true");
  await expect(look.locator(".send-need")).toHaveCount(0);
  expect((await ws.requests()).length).toBe(0);
});

test("review_chat_deleted: what is in the thread stays there, and Goober says so", async ({
  ws,
}) => {
  const { desk, folder } = await read(ws);
  const { page, session } = desk;
  await writeTwo(page);
  await page
    .getByRole("button", { name: "Send 2 comments", exact: true })
    .click();
  const look = lookIn(page);
  await look.getByRole("radio", { name: /Margo/ }).click();
  await ws.script([{ text: ["Then it is NaN."] }]);
  await send(look);
  await expect
    .poll(() => statesIn(ws, folder))
    .toEqual(["answered", "answered"]);
  await cardWith(page, FIRST).getByRole("button", { name: "Delete" }).click();
  await expect
    .poll(async () => plain(await desk.toast.innerText()))
    .toContain("Comment deleted here. It is still in the thread with Margo.");
  await expect.poll(() => statesIn(ws, folder)).toEqual(["answered"]);
  const { messages } = await lastThread(ws, session);
  expect(messages[0]?.body).toMatchObject({
    text: expect.stringContaining(FIRST),
  });

  // The message can be deleted as well. Then the comment that is left is named.
  await listIn(page).getByRole("button", { name: "Open thread" }).click();
  const first = page.locator(".thread [data-message][data-author=user]").last();
  await first.hover();
  await first.getByRole("button", { name: "Delete this message" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Delete it for good" }).click();
  await expect(dialog).toContainText("These can repeat it as well, and stay:");
  await expect(dialog).toContainText("1 comment on a change");
  expect(await violations(page)).toEqual([]);
});
