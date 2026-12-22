// A conversation as somebody uses it who has several agents and threads: taking
// something out of an answer, telling who has said what, finding a thread again.

import type { Page } from "@playwright/test";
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
