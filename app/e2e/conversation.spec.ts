// A conversation as somebody uses it who has several agents and threads: taking
// something out of an answer, telling who has said what, finding a thread again.

import type { Locator, Page } from "@playwright/test";
import { expect, test, violations, type Workspace } from "./workspace.ts";

const field = (page: Page) => page.getByRole("textbox", { name: /^Message/ });
const said = (page: Page) =>
  page.locator("body > #root > .unseen[role=status]");
const answers = (page: Page) => page.locator('[data-author="agent"]');

async function open(ws: Workspace, session: string): Promise<Page> {
  await ws.open("projects", "session", session);
  await expect(field(ws.page)).toBeFocused();
  return ws.page;
}

/** Ask with a text that somebody answers with this. */
async function ask(
  ws: Workspace,
  session: string,
  answer: string,
  text = "What do you say?",
): Promise<void> {
  await ws.script(
    [{ text: [answer] }],
    text.includes("@finch") ? "fireworks" : "anthropic",
  );
  await ws.call("session.send_message", { session_id: session, text });
  await ws.quiet(session);
}

/**
 * What would go to the clipboard from now on. The one of whoever runs this stays
 * as it is, so call it before anything that copies.
 */
async function watchCopies(page: Page): Promise<() => Promise<string[]>> {
  await page.evaluate(() => {
    const copies: string[] = [];
    Object.assign(window, { copies, canCopy: true });
    document.execCommand = (command) => {
      const { canCopy } = window as unknown as { canCopy: boolean };
      if (command === "copy" && canCopy)
        copies.push(getSelection()?.toString() ?? "");
      return canCopy;
    };
  });
  return () =>
    page.evaluate(() => (window as unknown as { copies: string[] }).copies);
}

/** Begins a thread at a message, and goes there. */
async function branchFrom(message: Locator): Promise<void> {
  await message.hover();
  await message
    .getByRole("button", { name: "Branch from this message" })
    .click();
  await expect(message.page()).toHaveURL(/\/thread\//);
}

/** The color of one place in what is on the screen, as it is drawn there. */
async function colorAt(page: Page, x: number, y: number): Promise<string> {
  const clip = { x, y, width: 1, height: 1 };
  const image = (await page.screenshot({ clip })).toString("base64");
  return page.evaluate(async (image) => {
    const bytes = Uint8Array.from(atob(image), (each) => each.charCodeAt(0));
    const picture = await createImageBitmap(new Blob([bytes]));
    const context = new OffscreenCanvas(1, 1).getContext("2d");
    context?.drawImage(picture, 0, 0);
    return String(context?.getImageData(0, 0, 1, 1).data);
  }, image);
}

// What an answer says --------------------------------------------------------------

test("copy_answer_and_code: what is shown is what goes along", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const copies = await watchCopies(page);
  const code = "cd app\nnpm test";
  const answer = `Run this, **please**:\n\n\`\`\`sh\n${code}\n\n\`\`\`\n\n- one\n- two`;
  await ask(ws, session, answer);

  const last = answers(page).last();
  const [copyAll, copyCode] = [
    last.getByRole("button", { name: "Copy this message" }),
    last.getByRole("button", { name: "Copy this code" }),
  ];
  // There for whoever points at the message, and not before.
  await expect(copyAll).toBeHidden();
  await last.hover();
  await copyCode.click();
  // No line end: a terminal would run the last line at once.
  expect(await copies()).toEqual([code]);
  await expect(said(page)).toHaveText("Copied.");
  // The keyboard is where it was, and nothing of it is left in the page.
  await expect(last.locator(".code-actions button")).toBeFocused();
  await expect(page.locator(".copy-field")).toHaveCount(0);

  await copyAll.click();
  await expect(last.locator(".message-actions")).toContainText("Copied");
  expect((await copies()).at(-1)).toBe(
    `Run this, **please**:\n\n\`\`\`sh\n${code}\n\`\`\`\n\n- one\n- two`,
  );

  // What nobody can see is named, here and where it goes.
  await ask(ws, session, "Plain words.");
  await answers(page).last().hover();
  const plain = answers(page).last().locator(".text");
  await answers(page)
    .last()
    .getByRole("button", { name: "Copy this message" })
    .click();
  expect((await copies()).at(-1)).toBe(await plain.innerText());
  await ask(ws, session, "Pay to \u{202e}moc.live\n\n```\na\u{202e}b\n```");
  const hidden = answers(page).last();
  await hidden.hover();
  await hidden.getByRole("button", { name: "Copy this message" }).click();
  const words = "Copied with hidden characters shown";
  await expect(hidden.locator(".message-actions button").first()).toBeVisible();
  await expect(hidden.locator(".message-actions")).toContainText(words);
  await expect(said(page)).toHaveText(`${words}.`);
  await hidden.getByRole("button", { name: "Copy this code" }).click();
  await expect(hidden.locator(".code-actions")).toContainText(words);
  expect((await copies()).slice(-2)).toEqual([
    "Pay to <U+202E>moc.live\n\n```\na<U+202E>b\n```",
    "a<U+202E>b",
  ]);
  expect(await violations(page)).toEqual([]);

  // With keys, and when it doesn't work.
  await page.evaluate(() => Object.assign(window, { canCopy: false }));
  await hidden.focus();
  const isOnCode = () =>
    page.evaluate(
      () => document.activeElement?.closest(".code-actions") !== null,
    );
  for (let presses = 0; presses < 9 && !(await isOnCode()); presses++)
    await page.keyboard.press("Tab");
  expect(await isOnCode()).toBe(true);
  const before = (await copies()).length;
  await page.keyboard.press("Enter");
  await expect(said(page)).toHaveText(
    "Not copied. Mark the text and press Command and C.",
  );
  await expect(hidden.locator(".code-actions")).not.toContainText("Copied");
  expect(await copies()).toHaveLength(before);
});

// Who has said it, and the buttons -------------------------------------------------

test("agent_mark_at_message: whose it is can be seen, and is never only a color", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ask(ws, session, "From the first one.");
  await ask(ws, session, "From the second one.", "And you, @finch?");
  await expect(answers(page)).toHaveCount(2);

  const seen: string[] = [];
  for (const [at, name] of ["Margo", "Finch"].entries()) {
    const message = answers(page).nth(at);
    // A name for whoever listens, and the first letter of it for whoever looks.
    await expect(message).toHaveAccessibleName(new RegExp(`^\\W?${name}`));
    await expect(message.getByRole("heading").first()).toContainText(name);
    const mark = message.locator(".avatar");
    await expect(mark).toHaveText(name.charAt(0));
    await expect(mark).toHaveAttribute("aria-hidden", "true");
    // The same mark as in the header, where the names are too.
    const above = page.locator(".session-header .avatar").nth(at);
    await expect(above).toHaveText(name.charAt(0));
    const colors: string[] = [];
    for (const each of [mark, above]) {
      const box = await each.boundingBox();
      if (!box) throw new Error("the mark is not on the screen");
      // Near its edge, where the letter isn't.
      colors.push(await colorAt(page, box.x + 3, box.y + box.height / 2));
    }
    expect(colors[0]).toBe(colors[1]);
    seen.push(colors[0] as string);
  }
  expect(seen[0]).not.toBe(seen[1]);
  // Whoever is no agent has a stop on the track, and no mark.
  await expect(page.locator('[data-author="user"] .avatar')).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
});

test("message_actions_apart: Delete is last, and no other button is near it", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ask(ws, session, "Yes.");
  const message = answers(page).last();
  await message.hover();
  const buttons = message.locator(".message-actions").getByRole("button");
  await expect(buttons).toHaveCount(3);
  const names = [
    "Copy this message",
    "Branch from this message",
    "Delete this message",
  ];
  const boxes = [];
  for (const [at, name] of names.entries()) {
    await expect(buttons.nth(at)).toHaveAccessibleName(name);
    const box = await buttons.nth(at).boundingBox();
    expect(box?.width).toBeGreaterThanOrEqual(32);
    expect(box?.height).toBeGreaterThanOrEqual(32);
    if (box) boxes.push(box);
  }
  const [, before, remove] = boxes;
  if (!before || !remove) throw new Error("not all of them are on the screen");
  expect(remove.x - before.x - before.width).toBeGreaterThanOrEqual(16);
  // The same way with keys.
  await message.focus();
  for (const name of names) {
    await page.keyboard.press("Tab");
    await expect(message.getByRole("button", { name })).toBeFocused();
  }
});

test("thread_bar_emphasis: sending is the main thing, and ending is quiet", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ask(ws, session, "Yes.");
  await branchFrom(answers(page).last());
  const thread = page.locator(".thread");
  await ws.script([{ text: ["Well."] }]);
  // The conversation that it branched from is beside it, with a field as well.
  const here = thread.getByRole("textbox", { name: /^Message/ });
  await here.fill("@margo why?");
  await here.press("Enter");
  await expect(thread.locator('[data-author="agent"]').last()).toContainText(
    "Well.",
  );
  await here.fill("And then?");
  const main = thread.locator(".button-main:visible");
  await expect(main).toHaveCount(1);
  await expect(main).toHaveAccessibleName(/^Send/);
  const back = thread.getByRole("button", { name: "Bring it back" });
  await expect(back).toHaveClass(/button-quiet/);
});
