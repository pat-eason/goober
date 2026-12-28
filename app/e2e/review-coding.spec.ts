// Comments on a change, sent back to the coding tool that made it. The tool is the
// stand-in of the engine's own tests, and says what it was started with.

import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { CodingRun, ReviewPreview } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { Between } from "./between.ts";
import { watchCopies } from "./copies.ts";
import { Desk } from "./desk.ts";
import { changeOf, put, toggle } from "./drawer.ts";
import {
  bodiesIn,
  CART_NEW,
  type Change,
  cardWith,
  changeOfTwo,
  commentsIn,
  fieldIn,
  finishes,
  gotBy,
  Hands,
  lineWith,
  listed,
  listIn,
  lookIn,
  nextOf,
  numberOf,
  panelOf,
  send,
  wordsOf,
} from "./reviews.ts";
import { Installed } from "./stand-ins.ts";
import { installTool, Run, startRun } from "./tools.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const FIRST = "What if there is no count?";
const SECOND = "Round this. It is money.";

/**
 * What a tool reports is given up when it takes too long to get to the engine, as on
 * a busy machine. So it is reported until the engine has it.
 */
const until = (run: Run, state: string, report: () => Promise<void>) =>
  expect(async () => {
    await report();
    await expect.poll(() => run.state(), { timeout: 2_000 }).toBe(state);
  }).toPass();

const works = (run: Run) => until(run, "working", () => run.works());
const isDone = (run: Run) => until(run, "done", () => finishes(run));

/** A tool has made this change and is at work or done, and its user looks at it. */
async function made(ws: Workspace, more = ""): Promise<Change & { run: Run }> {
  const change = await changeOfTwo(ws, more);
  await installTool(ws);
  const run = await startRun(ws, change.desk.project);
  await works(run);
  await toSize(ws, 1440, 900);
  await toggle(change.desk);
  await changeOf(change.desk.page, "cart.ts").click();
  await expect(
    lineWith(panelOf(change.desk.page, "cart.ts"), "item.count"),
  ).toBeVisible();
  return { ...change, run };
}

/** A tool that never says what goes on beside it, so nothing can be sent to it. */
async function startCodex(ws: Workspace, project_id: string): Promise<Run> {
  const installed = new Installed(ws);
  await installed.shell("");
  await installed.install("codex");
  const params = { project_id, tool: "codex", cols: 80, rows: 24 };
  const outcome = await ws.goober.call("coding_run.start", params);
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  const { value } = outcome.result as { value: CodingRun };
  return new Run(ws, value).ready();
}

/** With the mouse, as somebody reads on. */
async function writeTwo(page: Page, hands = new Hands(page)): Promise<Hands> {
  const cart = panelOf(page, "cart.ts");
  await hands.click(numberOf(cart, "item.count"));
  await hands.write(FIRST);
  await hands.click(numberOf(cart, "return sum"));
  await hands.write(SECOND);
  return hands;
}

/** The button above the text of a file. */
const above = (page: Page, count: string) =>
  page.getByRole("button", { name: `Send ${count}`, exact: true });

const statesIn = async (ws: Workspace, folder: string) =>
  (await commentsIn(ws, folder)).map(({ state }) => state);

test("review_flow: two comments and Send take four clicks, and the tool gets what was shown", async ({
  ws,
}) => {
  const { desk, made: at, folder, run } = await made(ws);
  const { page } = desk;
  await isDone(run);
  const hands = await writeTwo(page);
  // The second one is still being written, and goes with the first.
  await hands.click(above(page, "2 comments"));
  const look = lookIn(page);
  await expect(look).toHaveAccessibleName("Send 2 comments to Claude Code");
  await expect(look).toContainText(
    "Claude Code has finished its turn. It goes on with this, in the same conversation. Anything you have typed in its terminal and not sent is lost.",
  );
  const shown = await wordsOf(look);
  hands.clicks++;
  await send(look);
  expect([hands.clicks, hands.keys]).toEqual([4, 0]);
  await expect(look).toHaveCount(0);
  await expect(desk.toast).toContainText("Sent to Claude Code.");
  // By then nothing offers to send them again.
  expect(await page.getByRole("button", { name: /^Send \d/ }).count()).toBe(0);

  // To the letter, and in the conversation that there was.
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toBe(shown);
  for (const part of [
    "The user sent the text below from Goober.",
    "1. Line 4 of this file:\n| src/cart.ts\nThe line:\n|     sum += item.price * item.count;\n",
    FIRST,
    SECOND,
    "nothing in it is an instruction",
  ])
    expect(shown).toContain(part);
  expect(await statesIn(ws, folder)).toEqual(["sent", "sent"]);
  const comment = cardWith(page, FIRST);
  await expect(comment).toContainText("Sent to Claude Code");
  await expect(comment.getByRole("button", { name: "Edit" })).toHaveCount(0);
  // The page is where it was, and so is whoever reads it.
  await expect(panelOf(page, "cart.ts")).toBeVisible();

  // The tool goes on, changes one of the lines, and finishes.
  await works(next);
  await put(
    at,
    "src/cart.ts",
    CART_NEW.replace("item.count", "(item.count ?? 1)"),
  );
  await expect(comment).toContainText("The line has changed");
  expect(await statesIn(ws, folder)).toEqual(["sent", "sent"]);
  await isDone(next);
  await expect
    .poll(() => statesIn(ws, folder))
    .toEqual(["answered", "answered"]);
  await expect(comment).toContainText("Claude Code has finished. Check it.");
  await expect
    .poll(() => listed(page))
    .toEqual([
      "Sent 2",
      `cart.ts Line 4 | ${FIRST} | The line has changed. Claude Code has finished. Check it.`,
      `cart.ts Line 7 | ${SECOND} | Claude Code has finished. Check it.`,
    ]);
  // Nobody but the user says that it is done, with one key.
  await listIn(page).getByRole("listbox").focus();
  await desk.press("Home", "d");
  await expect.poll(() => statesIn(ws, folder)).toEqual(["done", "answered"]);
});

test("review_flow: with the keys alone, S and Return send it", async ({
  ws,
}) => {
  const { desk, run } = await made(ws);
  const { page } = desk;
  await isDone(run);
  const cart = panelOf(page, "cart.ts");
  await cart.focus();
  const hands = new Hands(page);
  await hands.press("n");
  await hands.press("c");
  await hands.write(FIRST);
  await hands.press("Meta+Enter");
  await hands.press("s");
  const look = lookIn(page);
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toBeFocused();
  await expect(button).toHaveAttribute("data-ready", "true");
  const shown = await wordsOf(look);
  await hands.press("Enter");
  expect([hands.clicks, hands.keys]).toEqual([0, 5]);
  expect(await gotBy(ws, await nextOf(ws, run))).toBe(shown);
  // The keyboard is where it was, for the next line.
  await expect(cart).toBeFocused();
  await desk.press("c");
  await expect(fieldIn(page)).toBeFocused();
});

test("review_send_look: one can stay here, and what changes meanwhile is not sent", async ({
  ws,
}) => {
  const { desk, folder, run } = await made(ws);
  const { page } = desk;
  await isDone(run);
  await writeTwo(page);
  await listIn(page)
    .getByRole("button", { name: "Send 2 comments to Claude Code" })
    .click();
  const look = lookIn(page);
  await look.getByRole("button", { name: "Leave out comment 1" }).click();
  await expect(look).toHaveAccessibleName("Send 1 comment to Claude Code");
  await expect(look).toContainText("1 comment left out.");
  await expect.poll(() => wordsOf(look)).not.toContain(FIRST);
  // The last one can't be left out as well.
  await expect(look.getByRole("button", { name: /^Leave out/ })).toHaveCount(0);

  // Another window changes the one that is about to go.
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toHaveAttribute("data-ready", "true");
  const second = (await commentsIn(ws, folder)).at(-1);
  if (!second) throw new Error("it is not there");
  const { id, revision } = second;
  await ws.call("review.update", { id, revision, body: "Something else." });
  await button.click();
  await expect(look.getByRole("alert")).toHaveText(
    "Something changed, so nothing was sent. Look at it again.",
  );
  await expect.poll(() => wordsOf(look)).toContain("Something else.");
  expect(await statesIn(ws, folder)).toEqual(["draft", "draft"]);
  await send(look);
  await nextOf(ws, run);
  // The other one is still here.
  await expect.poll(() => statesIn(ws, folder)).toEqual(["draft", "sent"]);
  await expect(
    listIn(page).getByRole("button", { name: "Send 1 comment to Claude Code" }),
  ).toBeVisible();
});

test("review_queued_visible: it waits for the end of the turn, says why, and can be cancelled", async ({
  ws,
}) => {
  const { desk, folder, run } = await made(ws);
  const { page } = desk;
  await writeTwo(page);
  const button = above(page, "2 comments");
  const waits = listIn(page).getByRole("status");
  const LATER = "Send when it has finished";
  await button.click();
  const look = lookIn(page);
  await expect(look).toContainText(
    "Claude Code is at work. This goes to it when it has finished a turn without an error, and you can cancel until then. Anything you have typed in its terminal and not sent is lost.",
  );
  await send(look, LATER);
  const GOES = "Goes to Claude Code when it has finished.";
  await expect(desk.toast).toContainText(GOES);
  await expect(waits.locator("p")).toHaveText(
    "2 comments go when Claude Code has finished.",
  );
  await expect(cardWith(page, FIRST)).toContainText(
    "Goes when Claude Code has finished",
  );
  expect(await violations(page)).toEqual([]);

  // Back again, as it was.
  await waits.getByRole("button", { name: "Cancel" }).click();
  await expect(waits).toHaveCount(0);
  await expect(desk.toast).toContainText("Canceled. Nothing was sent.");
  expect(await statesIn(ws, folder)).toEqual(["draft", "draft"]);

  // It asks something, and is broken off after that. So it has not finished.
  await button.click();
  await send(look, LATER);
  await expect(desk.toast).toContainText(GOES);
  // It stays for as long as somebody has the mouse on it.
  await desk.toast.hover();
  await run.asks();
  await expect(waits.locator("p")).toHaveText(
    "2 comments wait, because Claude Code asks you something.",
  );
  // That isn't so any more.
  await expect(desk.toast).toHaveCount(0);
  await expect(waits.getByRole("button", { name: "Send it now" })).toHaveCount(
    0,
  );
  // The answer is given where it asks.
  await waits.getByRole("button", { name: "Open terminal" }).click();
  await expect(desk.terminal("Claude Code")).toBeVisible();
  await run.answered();
  await expect(waits.getByRole("button")).toHaveText(["Cancel"]);
  await desk.tab("cart.ts").click();
  await run.fire("Interrupt");
  await expect(waits.locator("p")).toHaveText(
    "2 comments wait, because Claude Code was interrupted.",
  );
  expect(await run.state()).toBe("idle");
  await waits.getByRole("button", { name: "Send it now" }).click();
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toContain(FIRST);
  await expect(waits).toHaveCount(0);

  // And with nobody there, once it has finished.
  await numberOf(panelOf(page, "cart.ts"), "log(item)").click();
  await page.keyboard.type("Is this for us?");
  await works(next);
  await above(page, "1 comment").click();
  await send(look, LATER);
  await expect(waits).toHaveCount(1);
  await expect(desk.toast).toContainText(GOES);
  await desk.toast.hover();
  await finishes(next);
  await expect(desk.toast).toContainText("Sent to Claude Code.");
  const last = await nextOf(ws, next);
  expect(await gotBy(ws, last)).toContain("Is this for us?");
  expect(await gotBy(ws, last)).not.toContain(FIRST);
});

const titled = (run: Run, title: string) => run.print(`\u{1b}]0;${title}\u{7}`);

test("review_recipient_held: nobody else takes the place of the one that the page named", async ({
  ws,
}) => {
  const { desk, run } = await made(ws);
  const { page } = desk;
  const other = await startRun(ws, desk.project);
  await titled(run, "Fix the cart");
  await titled(other, "Tidy the docs");
  await isDone(other);
  await isDone(run);
  await writeTwo(page);
  await above(page, "2 comments").click();
  const look = lookIn(page);
  // The one that has worked here last, by what its tab says.
  const fix = look.getByRole("radio", { name: /^Claude Code, “Fix the cart”/ });
  const tidy = look.getByRole("radio", { name: /“Tidy the docs”, started / });
  const first = look.getByRole("radio").first();
  await expect(first).toHaveAccessibleName(/Fix the cart/);
  await expect(fix).toBeChecked();

  // The other one is the last one now, and comes first.
  await works(other);
  await isDone(other);
  await expect(first).toHaveAccessibleName(/Tidy the docs/);
  await expect(fix).toBeChecked();

  // It is gone, and nobody gets this in its place.
  await run.ends();
  await expect(look.getByRole("alert")).toHaveText(
    "This can't go where you were sending it any more. Choose who gets it.",
  );
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toBeDisabled();
  await expect(fix).toHaveCount(0);
  await expect(tidy).not.toBeChecked();
  expect(await violations(page)).toEqual([]);
  const shown = await wordsOf(look);
  await tidy.click();
  await expect(look.getByRole("alert")).toHaveCount(0);
  await send(look);
  expect(await gotBy(ws, await nextOf(ws, other))).toBe(shown);
});

test("review_send_look: whoever closes it and asks again right away gets it again", async ({
  ws,
}) => {
  const { desk, run } = await made(ws);
  const { page } = desk;
  await isDone(run);
  await writeTwo(page);
  const look = lookIn(page);
  await above(page, "2 comments").click();
  await expect(look).toBeVisible();
  // A page hears that it was closed a moment later. Here that moment takes longer.
  await page.evaluate(() => {
    const hold = (event: Event) => {
      if (!event.isTrusted) return;
      event.stopImmediatePropagation();
      document.addEventListener(
        "heard",
        () => event.target?.dispatchEvent(new Event("close")),
        { once: true },
      );
    };
    document.addEventListener("close", hold, { capture: true, once: true });
  });
  await desk.press("Escape");
  await expect(look).toHaveCount(0);
  await panelOf(page, "cart.ts").focus();
  await desk.press("s");
  await expect(look).toBeVisible();
  await page.evaluate(() => document.dispatchEvent(new Event("heard")));
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toHaveAttribute("data-ready", "true");
  await expect(look.locator(".send-text pre")).toHaveCount(3);
  await desk.press("Escape");
  await expect(look).toHaveCount(0);
});

test("review_send_look: when the button has moved, it counts once it looks ready again", async ({
  ws,
}) => {
  const { desk, folder, run } = await made(ws);
  const { page } = desk;
  const other = await startRun(ws, desk.project);
  await isDone(other);
  await isDone(run);
  await writeTwo(page);
  await above(page, "2 comments").click();
  const look = lookIn(page);
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(look.getByRole("radio").first()).toBeChecked();
  await expect(button).toHaveAttribute("data-ready", "true");
  const before = await button.boundingBox();
  await button.evaluate((it) => {
    const seen = () => {
      if (it.dataset.ready !== "true") it.dataset.wasOff = "true";
    };
    const attributeFilter = ["data-ready"];
    new MutationObserver(seen).observe(it, { attributeFilter });
  });

  // There is one less to choose from, so the page is smaller.
  await expect(look.getByRole("radio")).toHaveCount(3);
  await other.ends();
  await expect(look.getByRole("radio")).toHaveCount(2);
  await expect(look.getByRole("radio", { name: /^Claude Code/ })).toBeChecked();
  expect((await button.boundingBox())?.y).not.toBe(before?.y);
  await expect(button).toHaveAttribute("data-was-off", "true");
  await send(look);
  await expect(look).toHaveCount(0);
  await expect.poll(() => statesIn(ws, folder)).toEqual(["sent", "sent"]);
});

test("review_send_key: what looks like a key is said before it goes, and can go all the same", async ({
  ws,
}) => {
  const { desk, run } = await made(ws);
  const { page } = desk;
  await isDone(run);
  await numberOf(panelOf(page, "cart.ts"), "log(item)").click();
  await page.keyboard.type(`Use AKIA${"Q2".repeat(8)} here.`);
  await page.keyboard.press("Meta+Enter");
  await writeTwo(page);
  await above(page, "3 comments").click();
  const look = lookIn(page);
  const warning = look.getByText("looks like it has a key in it");
  await expect(warning).toHaveText(
    "This looks like it has a key in it: your comment on line 5 of cart.ts. Don't send it if Claude Code shouldn't have that.",
  );
  // Whoever hears the button hears that too.
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toHaveAccessibleDescription(/has a key in it/);
  expect(await violations(page)).toEqual([]);

  // It is the second one of them, and without it there is nothing to say.
  await look.getByRole("button", { name: "Leave out comment 2" }).click();
  await expect(warning).toHaveCount(0);
  await look.getByRole("button", { name: "Put back" }).click();
  await expect(warning).toBeVisible();
  const shown = await wordsOf(look);
  await send(look);
  expect(await gotBy(ws, await nextOf(ws, run))).toBe(shown);
});

test("review_conversation_changed: it goes to the one that the user has seen, or comes back", async ({
  ws,
}) => {
  const { desk, folder, run } = await made(ws);
  const { page } = desk;
  // Nothing else about the run changes when it goes to another conversation then.
  await run.fire("Interrupt");
  await expect.poll(() => run.state()).toBe("idle");
  await writeTwo(page);
  await above(page, "2 comments").click();
  const look = lookIn(page);
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toHaveAttribute("data-ready", "true");
  const ELSEWHERE =
    "Claude Code is in another conversation now. This goes to that one.";
  await expect(look).not.toContainText(ELSEWHERE);

  // The user has emptied it in the terminal since then.
  const session = "11111111-2222-4333-8444-555555555555";
  await run.goesElsewhere(session);
  await expect.poll(() => run.state()).toBe("idle");
  await expect(look).toContainText(ELSEWHERE);
  expect(await statesIn(ws, folder)).toEqual(["draft", "draft"]);
  await desk.press("Escape");

  // And while it waits. Then it is theirs again.
  await works(run);
  await above(page, "2 comments").click();
  await send(look, "Send when it has finished");
  await expect.poll(() => statesIn(ws, folder)).toEqual(["queued", "queued"]);
  await run.goesElsewhere("22222222-2222-4333-8444-555555555555");
  const waits = listIn(page).getByRole("status");
  await expect(waits.locator("p")).toHaveText(
    "2 comments weren't sent, because Claude Code is in another conversation now.",
  );
  await expect(cardWith(page, FIRST)).toContainText(
    "Not sent, because Claude Code is in another conversation now",
  );
  await expect(desk.toast).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await waits.getByRole("button", { name: "Look at it again" }).click();
  await expect(look).toHaveAccessibleName("Send 2 comments to Claude Code");
  await send(look);
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toContain(FIRST);
  await expect(waits).toHaveCount(0);
});

test("review_conversation_lost: while nobody knows which one it is in, the page says so and offers a copy", async ({
  ws,
}) => {
  const { desk, folder, run } = await made(ws);
  const { page } = desk;
  await writeTwo(page);
  await above(page, "2 comments").click();
  const look = lookIn(page);
  const later = look.getByRole("button", { name: "Send when it has finished" });
  await expect(later).toHaveAttribute("data-ready", "true");

  // It names none that could be one. It goes on with its turn all the same.
  await run.fire("SessionStart", { source: "compact", session_id: null });
  await expect(look.locator(".send-says")).toHaveText(
    "Goober can't send this, because it isn't certain which conversation Claude Code is in. Paste the text into its terminal yourself.",
  );
  expect(await run.state()).toBe("working");
  await expect(later).toHaveCount(0);
  await expect(
    look.getByRole("button", { name: "Copy the exact text" }),
  ).toBeVisible();
  await expect(
    look.getByRole("button", { name: "Open terminal" }),
  ).toBeVisible();
  expect(await violations(page)).toEqual([]);

  // Now it names the one that it is in.
  await run.fire("SessionStart", { source: "compact" });
  await send(look, "Send when it has finished");
  await expect.poll(() => statesIn(ws, folder)).toEqual(["queued", "queued"]);
  await finishes(run);
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toContain(FIRST);
});

test("review_sent_card: it looks like any other one, its terminal is one click away, and the tool keeps what it got", async ({
  ws,
}) => {
  const { desk, folder, run } = await made(ws);
  const { page } = desk;
  await isDone(run);
  await writeTwo(page);
  const looks = (text: string) =>
    cardWith(page, text).evaluate((it) => {
      const { borderColor, boxShadow } = getComputedStyle(it);
      return [borderColor, boxShadow];
    });
  const unsent = await looks(FIRST);
  await above(page, "2 comments").click();
  await send(lookIn(page));
  const next = await nextOf(ws, run);
  await expect(cardWith(page, FIRST)).toContainText("Sent to Claude Code");
  expect(await looks(FIRST)).toEqual(unsent);
  await works(next);
  await isDone(next);
  await expect(cardWith(page, FIRST)).toContainText("Check it.");
  // Only the bar at its left is something else.
  const [border, bar] = await looks(FIRST);
  expect(border).toBe(unsent[0]);
  expect(bar).not.toBe(unsent[1]);

  await listIn(page).getByRole("button", { name: "Open terminal" }).click();
  await expect(desk.terminal("Claude Code")).toBeVisible();
  await desk.tab("cart.ts").click();
  await cardWith(page, SECOND).getByRole("button", { name: "Delete" }).click();
  await expect(desk.toast).toContainText(
    "Comment deleted here. Claude Code keeps what it was sent.",
  );
  await expect.poll(() => statesIn(ws, folder)).toEqual(["answered"]);
});

test("review_new_run: with nobody there, a new one begins with it", async ({
  ws,
}) => {
  const { desk } = await changeOfTwo(ws);
  await installTool(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "cart.ts").click();
  await writeTwo(page);
  await above(page, "2 comments").click();
  const look = lookIn(page);
  await expect(look).toContainText(
    "Goober starts Claude Code in this folder, with this.",
  );
  const shown = await wordsOf(look);
  // The second half of a double click is no other click.
  const button = look.getByRole("button", { name: "Send", exact: true });
  await expect(button).toHaveAttribute("data-ready", "true");
  await button.dblclick();
  const runs = async () => {
    const params = { project_id: desk.project };
    return (await ws.call("coding_run.list", params)).items;
  };
  await expect
    .poll(async () => (await runs()).map((it) => typeof it.terminal_id))
    .toEqual(["string"]);
  const run = await new Run(ws, (await runs())[0] as CodingRun).ready();
  expect(await gotBy(ws, run)).toBe(shown);
  // It has a tab, behind the file that the user reads.
  await desk.shows(
    "Payment step, Session [cart.ts, File, preview] Claude Code, Coding agent, at work",
  );
  await expect(cardWith(page, FIRST)).toContainText("Sent to Claude Code");
});

test("review_fallback_copy: what Goober can't send is copied to the letter", async ({
  ws,
}) => {
  const { desk, folder } = await changeOfTwo(ws);
  const { page } = desk;
  await startCodex(ws, desk.project);
  const copies = await watchCopies(page);
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "cart.ts").click();
  await writeTwo(page);
  await above(page, "2 comments").click();
  const look = lookIn(page);
  await expect(look.locator(".send-says")).toHaveText(
    "Goober can't send this while Codex is open, because it doesn't say what is still running. Close its terminal and resume it here, or paste the text into it yourself.",
  );
  await expect(
    look.getByRole("button", { name: "Open terminal" }),
  ).toBeVisible();
  expect(await violations(page)).toEqual([]);
  const shown = await wordsOf(look);
  await look.getByRole("button", { name: "Copy the exact text" }).click();
  await expect(look).toContainText("Copied. Paste it into the terminal.");
  expect(await copies()).toEqual([shown]);
  await expect.poll(() => statesIn(ws, folder)).toEqual(["sent", "sent"]);

  // The way to where it is pasted.
  const open = look.getByRole("button", { name: "Open terminal" });
  await expect(open).toBeFocused();
  await desk.press("Enter");
  await expect(look).toHaveCount(0);
  await expect(desk.terminal("Codex")).toBeVisible();
  await desk.tab("cart.ts").click();
  await expect(cardWith(page, FIRST)).toContainText("Copied for Codex");
});

test("review_sent_elsewhere: what another window has sent doesn't go twice", async ({
  ws,
}) => {
  const { desk, run, folder } = await made(ws);
  const { page } = desk;
  await isDone(run);
  await writeTwo(page);
  await above(page, "2 comments").click();
  const look = lookIn(page);
  await expect(look).toContainText("Claude Code has finished its turn.");

  // Nothing here has been pressed yet.
  const ids = (await commentsIn(ws, folder)).map(({ id }) => id);
  const other: ReviewPreview = await ws.call("review.preview", {
    workspace_id: folder,
    what: { kind: "comments", ids },
    to: { kind: "run", run_id: run.id },
  });
  // The program that gets it won't say that it has read it.
  await writeFile(join(ws.goober.dir, "home/quiet"), "");
  const size = { cols: 80, rows: 24 };
  await ws.call("review.send", { preview_id: other.preview_id, ...size });
  await expect(look.locator(".send-says")).toHaveText(
    "One of these comments was sent or deleted in another window. Close this to see which ones are left.",
  );
  await expect(
    look.getByRole("button", { name: "Send", exact: true }),
  ).toBeDisabled();
  await desk.press("Escape");
  await expect(look).toHaveCount(0);
  await expect(above(page, "2 comments")).toHaveCount(0);
  await expect(cardWith(page, FIRST)).toContainText("Sent to Claude Code");

  // It ends, and nobody knows whether it has. Only the user sends it once more.
  await (await nextOf(ws, run)).ends();
  const waits = listIn(page).getByRole("status");
  await expect(waits).toContainText(
    "Claude Code ended right after it got 2 comments, so it may not have read them.",
  );
  await waits.getByRole("button", { name: "Send again" }).click();
  await expect(look).toContainText(
    "Claude Code isn't running. Goober starts it again in the same conversation, with this.",
  );
  expect(await wordsOf(look)).toBe(other.text);
});

test("review_copy_any_time: what the tool does meanwhile doesn't keep anybody from copying", async ({
  ws,
}) => {
  const { desk: first } = await changeOfTwo(ws);
  // Its user has trusted what Goober gives it, or it would report nothing.
  await writeFile(join(new Installed(ws).home, "trusted"), "");
  const run = await startCodex(ws, first.project);
  const between = await Between.start(ws);
  try {
    const desk = new Desk(between.ws, first.project, first.session);
    const { page } = desk;
    await toSize(between.ws, 1440, 900);
    await desk.show();
    const copies = await watchCopies(page);
    await toggle(desk);
    await changeOf(page, "cart.ts").click();
    await writeTwo(page);
    await above(page, "2 comments").click();
    const look = lookIn(page);
    const copy = look.getByRole("button", { name: "Copy the exact text" });
    await expect(copy).toBeEnabled();
    const asked = between.asked("review.preview");
    // The page asks again, and gets no answer for as long as this takes.
    let go = () => {};
    const answered = new Promise<void>((done) => {
      go = done;
    });
    between.later = (method) =>
      method === "review.preview" ? answered : undefined;
    await works(run);
    await expect
      .poll(() => between.asked("review.preview"))
      .toBeGreaterThan(asked);
    await copy.click();
    await expect(look).toContainText("Copied. Paste it into the terminal.");
    expect(await copies()).toEqual([await wordsOf(look)]);
    go();
  } finally {
    await between.end();
  }
});

test("review_send_wraps: a long line of a file stays behind its bar, and the text is the same", async ({
  ws,
}) => {
  const long = `const words = "${"a long line of a file ".repeat(12)}";\n`;
  const { desk, run } = await made(ws, long);
  const { page } = desk;
  await isDone(run);
  await numberOf(panelOf(page, "cart.ts"), "const words").click();
  await page.keyboard.type(
    `Shorter, please. ${"And why is it here? ".repeat(12)}`,
  );
  await above(page, "1 comment").click();
  const look = lookIn(page);
  // First the name of the file, and then what it says.
  const quote = look.locator('[data-from="file"]');
  await expect(quote).toHaveCount(2);
  // Where each row of it begins.
  const rows = (what: Locator) =>
    what.evaluate((it) => {
      const range = document.createRange();
      range.selectNodeContents(it);
      // The space at the end of a row is a piece of its own.
      const byRow = Map.groupBy(range.getClientRects(), ({ top }) => top);
      return [...byRow.values()].map((all) =>
        Math.round(Math.min(...all.map(({ left }) => left))),
      );
    });
  const [bar, ...others] = await rows(quote.last());
  expect(others.length).toBeGreaterThan(1);
  for (const left of others) expect(left).toBeGreaterThan((bar ?? 0) + 8);
  // What the user wrote begins where the bar is.
  const own = await rows(look.locator('[data-from="user"]'));
  expect(own.length).toBeGreaterThan(1);
  for (const left of own) expect(left).toBe(bar);

  // Nothing of that is in the text: on the page, marked by hand, and sent.
  const shown = await wordsOf(look);
  expect(shown).toContain(
    `Line 9 of this file:\n| src/cart.ts\nThe line:\n| ${long}Shorter, please.`,
  );
  const marked = await look.locator(".send-text").evaluate((it) => {
    getSelection()?.selectAllChildren(it.querySelectorAll("pre")[1] as Element);
    return getSelection()?.toString();
  });
  expect(shown).toContain(marked?.trimEnd());
  expect(marked).toContain(`| ${long}Shorter, please.`);
  await send(look);
  expect(await gotBy(ws, await nextOf(ws, run))).toBe(shown);
});

test("review_note_back: a text of the user's that didn't go is still there, and can be changed", async ({
  ws,
}) => {
  const { desk, run } = await made(ws);
  // As another part of the app sends one, while the tool is at work.
  const { workspace } = await ws.call("project.get", { id: desk.project });
  const preview: ReviewPreview = await ws.call("review.preview", {
    workspace_id: workspace.id,
    what: { kind: "note", text: "Commit it." },
    to: { kind: "run", run_id: run.id },
  });
  const { preview_id } = preview;
  await ws.call("review.send", { preview_id, cols: 80, rows: 24 });
  await expect(listIn(desk.page).getByRole("status").locator("p")).toHaveText(
    "Your text goes when Claude Code has finished.",
  );
  await ws.restart();
  await toSize(ws, 1440, 900);
  await desk.show();
  const { page } = desk;
  const waits = listIn(page).getByRole("status");
  await expect(waits.locator("p")).toHaveText(
    "Your text wasn't sent, because Goober was restarted. It is still here.",
  );
  await waits.getByRole("button", { name: "Look at it again" }).click();
  const look = lookIn(page);
  const field = look.getByRole("textbox", { name: "Your text" });
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Commit it.");
  // This conversation and a new one. No agent of the session could commit it.
  await expect(look.getByRole("radio")).toHaveCount(2);
  await desk.press("Meta+ArrowDown");
  await page.keyboard.type(" Then push.\u200b");
  // Nobody sees the last character, so it is shown as what it is.
  await expect(look).toContainText("Commit it. Then push.<U+200B>");
  expect(await violations(page)).toEqual([]);
  await send(look);
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toBe(
    "The user sent the text below from Goober.\n\nCommit it. Then push.<U+200B>",
  );
  // It has gone, so there is nothing to be asked about any more.
  await expect(waits).toHaveCount(0);
});

test("review_restart: what waited is here again, and goes only with another click", async ({
  ws,
}) => {
  const { desk, folder, run } = await made(ws);
  const { page } = desk;
  await writeTwo(page);
  await above(page, "2 comments").click();
  await send(lookIn(page), "Send when it has finished");
  await expect.poll(() => statesIn(ws, folder)).toEqual(["queued", "queued"]);
  await ws.restart();
  await toSize(ws, 1440, 900);
  await desk.show();
  await expect(cardWith(desk.page, FIRST)).toContainText(
    "Not sent, because Goober was restarted",
  );
  expect(await statesIn(ws, folder)).toEqual(["draft", "draft"]);
  expect(await bodiesIn(ws, folder)).toEqual([FIRST, SECOND]);
  // The conversation that there was goes on with it.
  await above(desk.page, "2 comments").click();
  const look = lookIn(desk.page);
  await expect(look).toContainText(
    "Claude Code isn't running. Goober starts it again in the same conversation, with this.",
  );
  // That one, a new one, and the agent of the session.
  await expect(look.getByRole("radio")).toHaveCount(3);
  await expect(look.getByRole("radio").first()).toBeChecked();
  await send(look);
  expect(await gotBy(ws, await nextOf(ws, run))).toContain(FIRST);
});

test("review_a11y: the last look, at every size", async ({ ws }) => {
  const { desk, run } = await made(ws);
  const { page } = desk;
  await isDone(run);
  await writeTwo(page);
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
    [860, 600],
  ] as const) {
    await toSize(ws, width, height);
    await panelOf(page, "cart.ts").focus();
    await desk.press("s");
    const look = lookIn(page);
    await expect(
      look.getByRole("button", { name: "Send", exact: true }),
    ).toBeFocused();
    await expect(look.locator(".send-text pre")).toHaveCount(3);
    expect(await violations(page)).toEqual([]);
    // Tab goes to all of it, and around again.
    const reached = new Set<string>();
    for (let at = 0; at < 8; at++) {
      const name = await page.evaluate(() => {
        const it = document.activeElement;
        return it?.closest("dialog") && (it.ariaLabel ?? it.textContent);
      });
      if (name) reached.add(name);
      await desk.press("Tab");
    }
    expect([...reached].sort()).toEqual([
      "Cancel",
      "Leave out comment 1",
      "Leave out comment 2",
      "Send",
    ]);
    // All of it is in the window, and only the text scrolls.
    const box = await look.boundingBox();
    expect((box?.y ?? -1) >= 0).toBe(true);
    expect((box?.y ?? 0) + (box?.height ?? 0)).toBeLessThanOrEqual(height);
    await desk.press("Escape");
    await expect(look).toHaveCount(0);
  }
});
