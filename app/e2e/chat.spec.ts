// Talking with agents, against an engine whose providers say what a test tells
// them to.

import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdir, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import type {
  ConfirmHow,
  MergePreview,
  Message,
  Versioned,
} from "@goober/protocol";
import type { Page } from "@playwright/test";
import { filesWith } from "./find.ts";
import {
  checkout,
  expect,
  expectReachable,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const field = (page: Page) => page.getByRole("textbox", { name: /^Message/ });
const messages = (page: Page) => page.locator("[data-message]");
const bar = (page: Page, name: string) => page.locator(`[data-bar="${name}"]`);
const said = (page: Page) =>
  page.locator("body > #root > .unseen[role=status]");

async function open(ws: Workspace, session: string): Promise<Page> {
  await ws.open("projects", "session", session);
  await expect(field(ws.page)).toBeFocused();
  return ws.page;
}

/** Leaves the message to the app. */
async function write(page: Page, text: string): Promise<void> {
  await field(page).fill(text);
  await field(page).press("Enter");
  await expect(field(page)).toHaveValue("");
}

/** The same, until the engine has it. */
async function send(page: Page, text: string): Promise<void> {
  await write(page, text);
  await expect(page.locator("[data-unsent]")).toHaveCount(0);
}

/** An amount of the engine's as the app should show it. */
function inDollars(micro: number): string {
  const digits = String(micro).padStart(7, "0");
  const [whole, rest] = [digits.slice(0, -6), digits.slice(-6)];
  return `$${whole}.${rest.replace(/0{1,4}$/, "")}`;
}

/**
 * The same with two digits that count and no more than four places, rounded up.
 * Only for less than $1.
 */
function atAGlance(micro: number): string {
  if (micro > 0 && micro < 100) return "less than $0.0001";
  const step = 10 ** Math.max(2, String(micro).length - 2);
  return inDollars(Math.ceil(micro / step) * step);
}

test("streaming: a reply grows in place, and what is stored in the end changes nothing", async ({
  ws,
}) => {
  const { session, margo } = await ws.talk();
  const page = await open(ws, session);
  await expect(
    page.getByText("No agent reads or answers anything until you write."),
  ).toBeVisible();
  await ws.script([{ text: ["# One\n\nFirst *part*, "], open: true }]);
  await send(page, "Tell me");
  await expect(messages(page)).toHaveCount(2);
  const reply = messages(page).last();
  await expect(reply).toContainText("First part,");
  await expect(reply).toHaveAttribute("data-state", "streaming");
  await expect(reply).toHaveAttribute("data-agent", margo);
  await expect(reply.locator("header")).toContainText("Margo");
  await expect(bar(page, "writing")).toContainText("Margo⁩ is writing");

  // From here on every element that goes away is noted.
  await reply.evaluate((reply) => {
    const gone: string[] = [];
    Object.assign(window, { gone, reply });
    new MutationObserver((all) => {
      for (const { removedNodes } of all)
        for (const node of removedNodes)
          if (node instanceof Element) gone.push(node.outerHTML);
    }).observe(reply.querySelector(".text") as Element, {
      childList: true,
      subtree: true,
    });
  });
  await ws.more({ text: ["and more.\n\n", "- a\n", "- b\n"], open: true });
  await expect(reply.locator("li")).toHaveText(["a", "b"]);
  await ws.more({ text: ["\nThe end."] });
  await expect(reply).toHaveAttribute("data-state", "complete");
  await expect(reply.locator(".text > *")).toHaveText([
    "One",
    "First part, and more.",
    /a\s*b/,
    "The end.",
  ]);
  await expect(bar(page, "writing")).toHaveCount(0);
  const seen = await page.evaluate(() => {
    const { gone, reply } = window as unknown as {
      gone: string[];
      reply: Element;
    };
    return { gone, same: reply.isConnected };
  });
  expect(seen).toEqual({ gone: [], same: true });
  const { messages: stored } = await ws.quiet(session);
  expect(stored.at(-1)?.body).toEqual({
    text: "# One\n\nFirst *part*, and more.\n\n- a\n- b\n\nThe end.",
  });

  // Joining in the middle shows all of it.
  await ws.script([{ text: ["Half"], open: true }]);
  await send(page, "Again");
  await expect(messages(page).last()).toContainText("Half");
  await page.reload();
  await expect(messages(page).last()).toContainText("Half");
  await ws.more({ text: [" and half"] });
  await expect(messages(page).last()).toContainText("Half and half");
});

test("streaming: several agents after each other, and the user knows who", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ws.script([{ text: ["One"], open: true }]);
  await ws.script([{ text: ["Two"], open: true }], "fireworks");
  await field(page).fill("@margo and then @finch please");
  await expect(page.locator(".composer-note")).toHaveText(
    "⁨Margo⁩ and ⁨Finch⁩ answer, in this order.",
  );
  await field(page).press("Enter");
  await expect(bar(page, "writing")).toContainText(/Margo.* is writing/);
  await expect(bar(page, "writing")).toContainText(/Finch.* is next/);
  await ws.more({});
  await expect(bar(page, "writing")).toContainText(/Finch.* is writing/);
  await expect(bar(page, "writing")).not.toContainText("next");
  await ws.more({}, "fireworks");
  await ws.quiet(session);
  await expect(messages(page).locator("header .name")).toHaveText([
    "Margo",
    "Finch",
  ]);
});

test("mentions: the list, the handle, and the engine asks who was named", async ({
  ws,
}) => {
  const { session, margo, finch } = await ws.talk();
  const page = await open(ws, session);
  const options = page.getByRole("option");
  await field(page).pressSequentially("Hi @");
  await expect(options).toHaveText([/Margo\s*@margo/, /Finch\s*@finch/]);
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("ArrowDown");
  const chosen = await field(page).getAttribute("aria-activedescendant");
  await expect(page.locator(`[id="${chosen}"]`)).toContainText("Finch");
  await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Escape");
  await expect(options).toHaveCount(0);
  await field(page).pressSequentially("fi");
  await expect(options).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("Hi @finch ");
  await field(page).pressSequentially("what now?");
  // In the middle of a text, with the pointer.
  await field(page).press("Home");
  await page.getByRole("button", { name: "Mention an agent" }).click();
  await options.getByText("@margo").click();
  await expect(field(page)).toHaveValue("@margo Hi @finch what now?");
  await expect(field(page)).toBeFocused();
  // A mail address is no mention, and neither is something in code.
  await field(page).fill("mail robin@");
  await expect(options).toHaveCount(0);

  await ws.script([{ text: ["Finch is first"] }], "fireworks");
  await send(page, "@finch what now?");
  const { messages: stored } = await ws.quiet(session);
  expect(stored.map(({ agent_id }) => agent_id)).toEqual([null, finch]);
  await expect(messages(page).first().locator(".mention")).toHaveText("@finch");
  expect(margo).not.toBe(finch);
});

test("mentions: who isn't in the session is in the list, and is offered a place", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  for (const name of ["Sol", "Soren"])
    await ws.call("agent.create", {
      handle: name.toLowerCase(),
      name,
      provider: "fireworks",
      model: "fake",
    });
  const page = await open(ws, session);
  const options = page.getByRole("option");
  const others = page.getByRole("group", { name: "Not in this session" });
  await field(page).pressSequentially("@");
  await expect(options).toHaveCount(4);
  await expect(others.getByRole("option")).toHaveCount(2);
  expect(await violations(page)).toEqual([]);
  // The keys go from the ones to the others.
  await page.keyboard.press("ArrowUp");
  await expect(options.last()).toHaveAttribute("aria-selected", "true");
  // With more written, whoever fits best is chosen again.
  await field(page).pressSequentially("so");
  await expect(options).toHaveCount(2);
  await expect(options.first()).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("@soren ");
  await expect(options).toHaveCount(0);
  await page.getByRole("button", { name: /^Add .?Soren/ }).click();
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("@soren ");
  await field(page).pressSequentially("@");
  await expect(others.getByRole("option")).toHaveCount(1);
});

test("mentions: a file of the project is named by a part of its name", async ({
  ws,
}) => {
  const { margo } = await ws.talk();
  const folder = await checkout(ws, "store");
  await mkdir(join(folder, "src/pay"), { recursive: true });
  for (const name of ["retry.ts", "retry-later.ts", "margo.ts"])
    await writeFile(join(folder, "src/pay", name), "export {};\n");
  const { id: channel_id } = await ws.call("channel.create", {
    name: "Store",
    agents: [margo],
  });
  const { id: project_id } = await ws.call("project.create", {
    agent_reading: false,
    channel_id,
    name: "Store",
    workspace: { kind: "folder", path: folder },
  });
  const { id } = await ws.call("session.create", { project_id, title: "Pay" });
  const page = await open(ws, id);
  const options = page.getByRole("option");
  const files = page.getByRole("group", { name: "Files" });
  // Those that have changed are there before somebody has begun to name one.
  await field(page).pressSequentially("Look at @");
  await expect(options).toHaveText([
    /^MMargo/,
    /^FFinch/,
    "margo.tssrc/pay",
    "retry-later.tssrc/pay",
    "retry.tssrc/pay",
  ]);
  await expect(page.locator(".mentions")).toContainText(
    "Type part of a name to find another file.",
  );
  await field(page).pressSequentially("retry");
  await expect(files.getByRole("option")).toHaveCount(2);
  expect(await violations(page)).toEqual([]);
  await options.filter({ hasText: "retry.ts" }).click();
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("Look at `src/pay/retry.ts` ");
  // Also by the folders, and with the keys.
  await field(page).pressSequentially("and @src/pay/retry-l");
  await expect(options).toHaveText(["retry-later.tssrc/pay"]);
  await page.keyboard.press("Enter");
  const both = "Look at `src/pay/retry.ts` and `src/pay/retry-later.ts` ";
  await expect(field(page)).toHaveValue(both);
  await expect(options).toHaveCount(0);

  // Once somebody is written out, Enter sends, whatever the files are called.
  await field(page).fill("Hello @margo");
  await expect(options).toHaveCount(0);
  await ws.script([{ text: ["Hello."] }]);
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("");
  await expect(messages(page).first()).toContainText("Hello @margo");
  await ws.quiet(id);
});

test("mentions: what is said beforehand is what the engine does", async ({
  ws,
}) => {
  const { session, margo, finch } = await ws.talk();
  const page = await open(ws, session);
  const name = new Map([
    [margo, "Margo"],
    [finch, "Finch"],
  ]);
  for (const text of [
    "nobody in particular",
    "@finch, @margo: both",
    "@FINCH!",
    "mail me@finch or @finch.example.com",
    "@finch. Yes",
    "use `@finch` in code",
    "```\n@finch\n```\nfor @margo",
    "\\@finch",
    "(@finch)",
    "@finchy",
    "@finch-",
    "~~~\n@margo\n~~~~\n@finch",
  ]) {
    await ws.script([{ text: ["ok"] }]);
    await ws.script([{ text: ["ok"] }], "fireworks");
    const before = (await ws.quiet(session)).messages.length;
    await field(page).fill(text);
    const note = await page.locator(".composer-note").innerText();
    const expected = [...note.matchAll(/Margo|Finch/g)].map(([each]) => each);
    await field(page).press("Control+Home");
    // Enter would also do, but not while a list is open.
    await page.getByRole("button", { name: "Send" }).click();
    await expect
      .poll(async () => (await ws.quiet(session)).messages.length)
      .toBe(before + 1 + expected.length);
    const { messages: all } = await ws.quiet(session);
    const asked = all.slice(before + 1).map(({ agent_id }) => agent_id ?? "");
    expect(
      asked.map((id) => name.get(id)),
      text,
    ).toEqual(expected);
    // What was not asked for would be there for the next one.
    await ws.scripted(async (engine) => {
      for (const provider of ["anthropic", "fireworks"])
        await engine.call("fake.requests", { provider });
    });
  }
});

test("stop: the reply ends at once, keeps what it has, and says so", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  for (const [round, how] of ["button", "key"].entries()) {
    await ws.script([{ text: ["So far"], open: true }]);
    await send(page, "@margo @finch go");
    // The one of this round. Until it is there, the last one is the one before.
    const reply = page.locator('[data-author="agent"]').nth(round);
    await expect(reply).toContainText("So far");
    if (how === "button")
      await page.getByRole("button", { name: "Stop" }).click();
    else await page.keyboard.press("Meta+.");
    await expect(reply).toHaveAttribute("data-state", "interrupted");
    await expect(reply).toContainText("So far");
    await expect(reply).toContainText("You stopped this.");
    await expect(page.getByRole("button", { name: "Stop" })).toHaveCount(0);
    const stored = await ws.quiet(session);
    // Finch was not asked any more.
    expect(stored.messages.at(-1)).toMatchObject({
      state: "interrupted",
      end: { code: "stopped" },
      body: { text: "So far" },
    });
    // The field still has the keyboard, or has it again.
    await field(page).focus();
  }
});

test("markdown_inert: nothing that somebody writes does anything", async ({
  ws,
}) => {
  const asked: string[] = [];
  const canary = createServer((request, response) => {
    asked.push(request.url ?? "");
    response.end();
  }).listen(0, "127.0.0.1");
  await once(canary, "listening");
  const at = `http://127.0.0.1:${(canary.address() as AddressInfo).port}`;
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const dialogs: string[] = [];
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    void dialog.dismiss();
  });
  const bad = [
    `<script>alert("script"); fetch("${at}/script")</script>`,
    `<img src="${at}/img" onerror="alert('onerror')">`,
    `![a picture](${at}/markdown.png) ![another](https://127.0.0.1/x.png)`,
    `[a script](javascript:alert(1)) [data](data:text/html,<script>alert(2)</script>)`,
    `<a href="${at}/a" onclick="alert(3)">tag</a> <iframe src="${at}/frame"></iframe>`,
    `<style>@import url(${at}/css)</style> <link rel=prefetch href="${at}/link">`,
    `[x](https://example.com "onmouseover=alert(4)") <svg onload=alert(5)>`,
    `\`\`\`html\n<img src=${at}/code onerror=alert(6)>\n\`\`\``,
    `| <img src=${at}/cell> | b |\n|---|---|\n| **<b onclick=alert(7)>c</b>** | d |`,
  ].join("\n\n");
  await ws.script([{ text: [bad.slice(0, 200), bad.slice(200)] }]);
  await send(page, bad);
  await ws.quiet(session);
  await expect(messages(page)).toHaveCount(2);
  for (const message of await messages(page).all()) {
    // All of it is there to read.
    await expect(message).toContainText('<script>alert("script")');
    await expect(message).toContainText("onerror=\"alert('onerror')\"");
    await expect(message).toContainText("Picture, not loaded: a picture");
    await expect(message).toContainText("a script (javascript:alert(1))");
    const elements = await message
      .locator(".text *")
      .evaluateAll((all) => [
        ...new Set(all.map(({ localName }) => localName)),
      ]);
    for (const name of ["script", "img", "iframe", "style", "link", "svg"])
      expect(elements).not.toContain(name);
    // Whatever can be clicked leads to an address that the app has checked.
    const links = await message
      .locator("a")
      .evaluateAll((all) => all.map((a) => (a as HTMLAnchorElement).href));
    expect(links).toEqual(["https://127.0.0.1/x.png", "https://example.com/"]);
    for (const text of ["a script", "tag", "data"])
      await message.getByText(text).first().click();
  }
  expect(dialogs).toEqual([]);
  expect(page.url()).toContain("app://goober/index.html");
  expect(ws.goober.app.windows()).toHaveLength(1);
  // Longer than anything would take that was going to ask for something.
  await page.evaluate(() => new Promise((done) => setTimeout(done, 500)));
  expect(asked).toEqual([]);
  canary.close();
});

test("hidden: characters that nobody sees are named", async ({ ws }) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ws.script([
    {
      text: [
        "Run \u{202e}txt.exe\u{202c} and `a\u{200b}b`\n\n```\nx\u{2066}y\n```\n\n\u{1f468}\u{200d}\u{1f469} [click\u{2060}](https://example.com/\u{202e}x)",
      ],
    },
  ]);
  await send(page, "Show me \u{e0041}");
  await ws.quiet(session);
  await expect(messages(page).first().locator(".hidden-character")).toHaveText([
    "U+E0041",
  ]);
  const reply = messages(page).last();
  await expect(reply.locator(".hidden-character")).toHaveText([
    "U+202E",
    "U+202C",
    "U+200B",
    "U+2066",
    "U+2060",
  ]);
  await expect(reply).toContainText("\u{1f468}\u{200d}\u{1f469}");
  await expect(reply.locator(".address")).toHaveText(
    "https://example.com/%E2%80%AEx",
  );
});

/** Keep what would go to the browser, and return a way to read it. */
async function catchOpened(ws: Workspace): Promise<() => Promise<string[]>> {
  const { app } = ws.goober;
  await app.evaluate(({ shell }) => {
    const opened: string[] = [];
    Object.assign(globalThis, { opened });
    shell.openExternal = async (url) => void opened.push(url);
  });
  return () =>
    app.evaluate(() => (globalThis as unknown as { opened: string[] }).opened);
}

test("agent_links_ask: a link shows where it leads, and asks", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const opened = await catchOpened(ws);
  const evil = "https://evil.example/?q=what-you-said";
  await ws.script([
    {
      text: [
        `[https://bank.example](${evil}) and https://docs.example.com/a and https://docs.example.com:8443/b and [local](file:///etc/hosts) [js](javascript:alert(1))`,
      ],
    },
  ]);
  await send(page, "Links please");
  await ws.quiet(session);
  const links = messages(page).last().locator("a");
  await expect(links).toHaveText([
    `https://bank.example ${evil}`,
    "https://docs.example.com/a",
    "https://docs.example.com:8443/b",
  ]);
  const dialog = page.getByRole("dialog");
  await links.first().click();
  await expect(dialog).toContainText("Open evil.example?");
  await expect(dialog.getByLabel("Address")).toHaveValue(evil);
  await expect(dialog).toContainText("An agent can have put something");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  expect(await violations(page)).toEqual([]);
  expect(await opened()).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  // A double click is one click on the link, and none on what comes after it.
  await links.first().dblclick();
  await expect(dialog).toBeVisible();
  await dialog
    .getByRole("link", { name: "Open" })
    .dispatchEvent("click", { detail: 2 });
  expect(await opened()).toEqual([]);
  await page.keyboard.press("Escape");
  // The middle button asks as well.
  await links.first().click({ button: "middle" });
  await dialog.getByRole("link", { name: "Open" }).click();
  await expect.poll(opened).toEqual([evil]);
  await expect(dialog).toHaveCount(0);

  // Once the user has said so, this site opens, and no other.
  await links.nth(1).click();
  await dialog
    .getByRole("checkbox", { name: /docs\.example\.com without asking/ })
    .check();
  await dialog.getByRole("link", { name: "Open" }).click();
  await expect.poll(async () => (await opened()).length).toBe(2);
  await expect
    .poll(() => ws.call("settings.get", { keys: ["links.allowed_sites"] }))
    .toEqual({ "links.allowed_sites": ["docs.example.com"] });
  await links.nth(2).click();
  await expect
    .poll(opened)
    .toEqual([
      evil,
      "https://docs.example.com/a",
      "https://docs.example.com:8443/b",
    ]);
  await expect(dialog).toHaveCount(0);
  await links.first().click();
  await expect(dialog).toBeVisible();
  // The next question does not go away with the one before.
  await page.evaluate(() => {
    document.querySelector("dialog")?.close();
    document.querySelector<HTMLElement>("a.link")?.click();
  });
  await page.evaluate(() => new Promise((done) => setTimeout(done)));
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);

  // A script can neither open it nor answer.
  await links.first().evaluate((link: HTMLElement) => link.click());
  await expect(dialog).toBeVisible();
  await dialog
    .getByRole("link", { name: "Open" })
    .evaluate((link: HTMLElement) => link.click());
  await expect(dialog).toHaveCount(0);
  expect(await opened()).toHaveLength(3);

  // And it can be taken back.
  await ws.open("settings", "links");
  await page.getByRole("button", { name: "Remove docs.example.com" }).click();
  await expect(page.getByText("There are none.")).toBeVisible();
  await ws.open("projects", "session", session);
  await links.nth(1).click();
  await expect(dialog).toBeVisible();
});

test("cost: each reply shows what the books say, and says when nobody knows", async ({
  ws,
}) => {
  const { session, project } = await ws.talk();
  const page = await open(ws, session);
  const usage = { input: 1234, output: 56, cache_read: 700, cache_write: 80 };
  // The same agent twice in one exchange, with different costs.
  await ws.script([
    { text: ["@finch what do you think?"], usage },
    { text: ["Good"], usage: { ...usage, output: 999 } },
  ]);
  await ws.script([{ text: ["I agree, @margo"], usage }], "fireworks");
  await send(page, "What does this cost?");
  await ws.quiet(session);
  const ledger = () =>
    JSON.parse(
      execFileSync("sqlite3", [
        "-readonly",
        "-json",
        join(ws.goober.dir, "goober.db"),
        "SELECT message_id AS id, cost_micro_usd AS cost FROM usage_event ORDER BY rowid",
      ]).toString(),
    ) as { id: string; cost: number | null }[];
  const books = ledger();
  expect(books).toHaveLength(3);
  expect(new Set(books.map(({ cost }) => cost)).size).toBe(3);
  let rounded = 0;
  for (const { id, cost } of books) {
    const message = page.locator(`[data-message="${id}"]`);
    const amount = message.locator(".message-cost .amount");
    // It begins the line, so its first letter can be a large one.
    const asSeen = { useInnerText: true, ignoreCase: true };
    await expect(amount).toHaveText(atAGlance(cost as number), asSeen);
    // Every digit for whoever asks, with the mouse or with the keyboard.
    const exact = inDollars(cost as number);
    if (exact === atAGlance(cost as number)) continue;
    rounded++;
    await expect(amount).toHaveAttribute("title", `Exactly ${exact}`);
    await page.locator(".log").press("Enter");
    while (!(await message.evaluate((it) => it === document.activeElement)))
      await page.keyboard.press("ArrowUp");
    await expect(amount).toHaveText(
      `${atAGlance(cost as number)}, exactly ${exact}`,
      asSeen,
    );
  }
  expect(rounded).toBe(3);
  const total = books.reduce((sum, { cost }) => sum + (cost ?? 0), 0);
  await expect(page.locator(".session-cost")).toHaveAttribute(
    "title",
    `This session has cost ${inDollars(total)}`,
  );
  await expect(page.locator(".today")).toHaveAttribute(
    "title",
    `Spent today: ${inDollars(total)}.`,
  );
  await expect(page.locator(".today")).toContainText("of $10");
  // Also on a screen without a conversation, when somebody else spends.
  await ws.open("agents");
  await ws.script([{ text: ["One more"], usage }]);
  await ws.call("session.send_message", { session_id: session, text: "Go" });
  await ws.quiet(session);
  const more = ledger().reduce((sum, { cost }) => sum + (cost ?? 0), 0);
  expect(more).toBeGreaterThan(total);
  await expect(page.locator(".today")).toHaveAttribute(
    "title",
    `Spent today: ${inDollars(more)}.`,
  );

  // Without limits a model without a price can be used.
  const { agent } = await ws.call("agent.create", {
    handle: "free",
    name: "Free",
    provider: "fireworks",
    model: "accounts/fireworks/models/unlisted",
  });
  await ws.call("project.set_agents", { id: project, agents: [agent.id] });
  await ws.call("limits.set", { burst_ask: "off", daily_stop: "off" });
  const other = await ws.call("session.create", { project_id: project });
  await ws.script([{ text: ["Hello"], usage }], "fireworks");
  await open(ws, other.id);
  await send(page, "@free hello");
  await ws.quiet(other.id);
  expect(ledger().at(-1)?.cost).toBeNull();
  await expect(messages(page).last()).toContainText("Cost unknown");
  await expect(page.locator(".session-cost .code")).toHaveText("cost unknown");
  await expect(page.locator(".today")).not.toContainText("of");
});

test("continue_prompt: a person says yes, once, to the amount that is shown", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const question = bar(page, "question");
  const requests = async () => (await ws.requests()).length;
  await ws.call("limits.set", { burst_ask: { micro_usd: 100 } });
  await send(page, "First");
  await expect(question).toContainText(/Continue\? The reply from .*Margo/);
  const { burst } = await ws.call("message.list", { session_id: session });
  const reserve = burst?.question?.reserve_micro_usd as number;
  await expect(question).toContainText(`costs ${atAGlance(reserve)} at most`);
  await expect(question.locator(".bar-text")).toHaveAttribute(
    "title",
    new RegExp(`Exactly \\${inDollars(reserve)} at most for this reply`),
  );
  await expect(question).toContainText("passes $0.0001");
  // Nothing has the keyboard that would say yes to a key that is still down.
  await expect(field(page)).toBeFocused();
  expect(await violations(page)).toEqual([]);
  expect(await requests()).toBe(0);

  // No: nothing is sent.
  await question.getByRole("button", { name: "Stop" }).click();
  await expect(question).toHaveCount(0);
  await ws.quiet(session);
  expect(await requests()).toBe(0);

  // Yes. A double click is one, also when the next question is there by then.
  await ws.script([{ text: ["Yes"] }]);
  await ws.script([{ text: ["No"] }], "fireworks");
  await send(page, "@margo and @finch");
  await question.getByRole("button", { name: "Continue" }).dblclick();
  await expect(question).toContainText("Finch");
  expect(await requests()).toBe(1);
  await question
    .getByRole("button", { name: "Continue" })
    .dispatchEvent("click", { detail: 2 });
  // Something that was asked for later has its answer.
  await page.evaluate(() => window.goober.invoke("limits.get"));
  await expect(question).toContainText("Finch");
  expect(await requests()).toBe(1);

  // Somebody else was faster. The request leaves once.
  const now = (await ws.call("message.list", { session_id: session })).burst;
  const yes = await question
    .getByRole("button", { name: "Continue" })
    .elementHandle();
  await Promise.all([
    ws.goober.call("burst.continue", {
      id: now?.id,
      question: now?.question?.id,
    }),
    // The button can be gone by then, and then this does nothing.
    yes?.evaluate((button) => (button as HTMLElement).click()),
  ]);
  await ws.quiet(session);
  await expect(question).toHaveCount(0);
  expect(await requests()).toBe(2);

  // Without a limit nobody asks.
  await ws.call("limits.set", { burst_ask: "off" });
  await ws.script([{ text: ["Third"] }]);
  await send(page, "Third");
  await expect(messages(page).last()).toContainText("Third");
  await ws.quiet(session);
  await expect(question).toHaveCount(0);
});

test("questions: what has to change first has a way there", async ({ ws }) => {
  const { session, margo } = await ws.talk();
  const page = await open(ws, session);
  const question = bar(page, "question");
  await ws.call("secrets.delete", { provider: "anthropic" });
  await send(page, "Without a key");
  await expect(question).toContainText("has no key to answer with");
  await question.getByRole("link", { name: "Add a key" }).click();
  await expect(page.locator("main h1")).toHaveText("Models and keys");
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await page
    .getByRole("main")
    .getByRole("link", { name: /^Back to .*Payment step/ })
    .first()
    .click();
  await ws.call("limits.set", { daily_stop: { micro_usd: 1 } });
  await question.getByRole("button", { name: "Try again" }).click();
  await expect(question).toContainText("Your limit for today");
  await expect(question.getByRole("link", { name: "Limits" })).toHaveAttribute(
    "href",
    "#/settings/limits",
  );
  await ws.call("limits.set", { daily_stop: { micro_usd: 10_000_000 } });
  await ws.call("agent.update", { id: margo, model: "claude-unheard-of" });
  await question.getByRole("button", { name: "Try again" }).click();
  await expect(question).toContainText("doesn't know what");
  await question.getByRole("link", { name: "Enter the price" }).click();
  await expect(page.locator("main h1")).toHaveText("Margo");
  // The way back stays while another model is looked for.
  const main = page.getByRole("main");
  const back = main.getByRole("link", { name: /^Back to .*Payment step/ });
  await expect(back).toBeVisible();
  await main.getByRole("button", { name: "Change model" }).click();
  await expect(main.getByRole("form")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(main.getByRole("form")).toHaveCount(0);
  await ws.call("agent.update", { id: margo, model: "claude-opus-5-5" });
  await back.click();
  await ws.script([{ text: ["There we are"] }]);
  await question.getByRole("button", { name: "Try again" }).click();
  await expect(messages(page).last()).toContainText("There we are");
});

test("queue_visible: what is said meanwhile waits, can be taken back, and has its turn", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const waiting = page.locator("[data-queued]");
  await ws.script([
    { text: ["Busy"], open: true },
    { text: ["Second done"] },
    { text: ["Third done"] },
  ]);
  await send(page, "First");
  await expect(messages(page).last()).toContainText("Busy");
  for (const text of ["Second", "Not this", "Third"]) await send(page, text);
  await expect(waiting).toHaveText([
    /waits for its turn.*Second/s,
    /number 2.*Not this/s,
    /number 3.*Third/s,
  ]);
  await expect(messages(page)).toHaveCount(2);
  await field(page).fill("Something else");
  await waiting.nth(1).getByRole("button", { name: "Take back" }).click();
  await expect(waiting).toHaveCount(2);
  await expect(field(page)).toHaveValue("Something else\n\nNot this");
  await field(page).fill("Something else");
  await ws.more({});
  await expect(messages(page).filter({ hasText: "Third done" })).toBeVisible();
  await expect(waiting).toHaveCount(0);
  const { messages: all } = await ws.quiet(session);
  expect(all.map(({ body }) => body !== "purged" && body?.text)).toEqual([
    "First",
    "Busy",
    "Second",
    "Second done",
    "Third",
    "Third done",
  ]);
  // It was in the queue and then in the field, and both have let go of it. The log of
  // the database can have what was in a field until the engine ends.
  await ws.restart();
  await expect.poll(() => filesWith(ws.goober.dir, "Not this")).toEqual([]);
  expect(await filesWith(ws.goober.dir, "Something else")).not.toEqual([]);
});

test("purge_message: it asks, the text is gone everywhere, and its place stays", async ({
  ws,
}) => {
  const { session, project } = await ws.talk();
  const page = await open(ws, session);
  const canary = "canary-4f1d9c";
  await ws.script([{ text: [`It says ${canary} here`] }]);
  await send(page, "A question");
  await ws.quiet(session);
  const reply = messages(page).last();
  await expect(reply).toContainText(canary);
  expect((await filesWith(ws.goober.dir, canary)).length).toBeGreaterThan(0);

  const dialog = page.locator("dialog");
  // With the keyboard: into the messages, to this one, and to its button.
  await page.getByRole("region", { name: /^What was said/ }).focus();
  await page.keyboard.press("Enter");
  await expect(reply).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(messages(page).first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  // Those that change nothing come first.
  for (const name of ["Copy", "Hand off from", "Branch from", "Delete"]) {
    await page.keyboard.press("Tab");
    await expect(
      reply.getByRole("button", { name: `${name} this message` }),
    ).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await expect(dialog).toContainText("What goes: the text of this message");
  await expect(dialog).toContainText("What stays:");
  await expect(dialog).toContainText(
    "It can't reach Time Machine backups, snapshots of the disk, or text already sent to a provider.",
  );
  await expect(dialog).toContainText("the way back to the version before");
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(reply).toContainText(canary);

  await reply.hover();
  await reply.getByRole("button", { name: "Delete this message" }).click();
  await dialog.getByRole("button", { name: "Delete it for good" }).click();
  await expect(reply).toContainText("What was said here was deleted for good.");
  // Nothing was made from it, so there is nothing more to ask.
  await expect(dialog).toHaveCount(0);
  // Who said it and what it cost is still there.
  await expect(reply.locator("header")).toContainText("Margo");
  await expect(reply.locator(".message-cost")).toBeVisible();
  expect(await page.content()).not.toContain(canary);
  await expect.poll(() => filesWith(ws.goober.dir, canary)).toEqual([]);

  // Not while somebody is writing who is shown it.
  await ws.script([{ text: ["Writing"], open: true }]);
  await send(page, "Go on");
  await expect(messages(page).last()).toContainText("Writing");
  await messages(page).first().hover();
  await messages(page)
    .first()
    .getByRole("button", { name: "Delete this message" })
    .click();
  await dialog.getByRole("button", { name: "Delete it for good" }).click();
  await expect(dialog.getByRole("alert")).toContainText(
    "An agent is writing here",
  );
  await page.keyboard.press("Escape");
  await ws.more({});
  await ws.quiet(session);

  // The whole session, with its title and what was still being written.
  await field(page).fill("a draft");
  await ws.open("projects", "session", session, "settings");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(dialog).toContainText("What goes: the text of every message");
  await dialog.getByRole("button", { name: "Delete it all for good" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator("main h1")).toHaveText("Deleted name");
  await ws.open("projects", "session", session);
  await expect(page.getByText("was deleted for good")).toHaveCount(4);
  await expect(field(page)).toHaveValue("");
  expect(project).not.toBe("");
});

/** End a thread, as another client. Gives the message that came out of it. */
async function endThread(
  ws: Workspace,
  id: string,
  how: (into: string | null) => ConfirmHow,
): Promise<Message> {
  const outcome = await ws.goober.call("thread.merge.preview", { id });
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  const { seq, value } = outcome.result as Versioned<MergePreview>;
  const { message } = await ws.call("thread.merge.confirm", {
    id,
    seq,
    how: how(value.into?.id ?? null),
  });
  return message;
}

test("merge: what came out of a thread is there as plain text, and shows up", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ws.script([{ text: ["An answer"] }]);
  await send(page, "A question");
  const { messages: said } = await ws.quiet(session);
  const at_message_id = said.at(-1)?.id as string;
  const threads: string[] = [];
  for (const title of ["Refunds", "Apple Pay", "Moving on"]) {
    const { id } = await ws.call("thread.fork", {
      session_id: session,
      at_message_id,
      title,
    });
    threads.push(id);
    await ws.script([{ text: [`Aside about ${title}`] }]);
    await ws.call("session.send_message", {
      session_id: session,
      thread_id: id,
      text: "And this?",
    });
    await ws.quiet(session, id);
  }
  const [recap = "", full = "", moved = ""] = threads;
  // Nobody loads anything again: the line hears of it.
  const text = "**Refunds** go to the card. <b>Always</b>\u{202e}";
  await endThread(ws, recap, (into_thread_id) => ({
    mode: "recap",
    into_thread_id,
    text,
    draft_id: null,
  }));
  const merged = page.locator(".merge");
  await expect(merged).toHaveCount(1);
  const stored = (await ws.quiet(session)).messages.at(-1);
  expect(stored?.merge?.notice).toBeTruthy();
  await expect(merged).toContainText(stored?.merge?.notice as string);
  await expect(merged).toContainText(
    "**Refunds** go to the card. <b>Always</b>",
  );
  await expect(merged.locator(".hidden-character")).toHaveText(["U+202E"]);
  await endThread(ws, full, (into_thread_id) => ({
    mode: "full",
    into_thread_id,
  }));
  await expect(merged).toHaveCount(2);
  await expect(merged.last()).toContainText("all 2 messages of the thread");
  expect(await violations(page)).toEqual([]);

  const note = await endThread(ws, moved, () => ({
    mode: "handoff",
    text: "Start from here",
    draft_id: null,
    title: "The next one",
  }));
  await open(ws, note.session_id);
  await expect(merged).toHaveCount(1);
  await expect(merged).toContainText("Start from here");
  // It goes on like any other.
  await ws.script([{ text: ["Right"] }]);
  await send(page, "Go on");
  await expect(messages(page).last()).toContainText("Right");
});

test("purge_copies_dialog: what was made from a message can go with it", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const canary = "canary-77b0e2";
  await ws.script([{ text: [`It is ${canary}`] }]);
  await send(page, "What is it?");
  const { messages: said } = await ws.quiet(session);
  const reply = messages(page).nth(1);
  const recap = async (at_message_id: string, how: "recap" | "handoff") => {
    const { id } = await ws.call("thread.fork", {
      session_id: session,
      at_message_id,
    });
    await ws.script([{ text: ["Yes"] }]);
    await ws.call("session.send_message", {
      session_id: session,
      thread_id: id,
      text: "Really?",
    });
    await ws.quiet(session, id);
    const text = `They said ${canary}.`;
    return endThread(ws, id, (into_thread_id) =>
      how === "recap"
        ? { mode: how, into_thread_id, text, draft_id: null }
        : { mode: how, text, draft_id: null, title: "Elsewhere" },
    );
  };
  const at = said.at(-1)?.id as string;
  await recap(at, "recap");
  const note = await recap(at, "handoff");
  await expect(messages(page)).toHaveCount(3);

  const dialog = page.locator("dialog");
  const ask = async () => {
    await reply.hover();
    await reply.getByRole("button", { name: "Delete this message" }).click();
  };
  await ask();
  await dialog.getByRole("button", { name: "Delete it for good" }).dblclick();
  await expect(dialog.locator("h2")).toHaveText(
    "Delete what was made from it too?",
  );
  await expect(dialog.locator("li")).toHaveText([
    "1 recap that a thread came back with",
    /^1 note that a session starts with, in .Elsewhere.$/,
  ]);
  // The second half of a late double click.
  await dialog
    .getByRole("button", { name: "Delete these too" })
    .dispatchEvent("click", { detail: 2 });
  await page.evaluate(() => window.goober.invoke("limits.get"));
  await expect(dialog.locator("li")).toHaveCount(2);
  // Nothing has been said yes to, and Enter would keep them.
  await expect(dialog.getByRole("button", { name: "Keep them" })).toBeFocused();
  expect(await violations(page)).toEqual([]);
  await expect(reply).toContainText("was deleted for good");
  await expect(page.locator(".merge")).toContainText(canary);
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  expect((await ws.call("message.get", { id: note.id })).body).toEqual({
    text: `They said ${canary}.`,
  });
  // Keeping them is not for ever.
  const made = reply.getByRole("button", { name: "What was made from it" });
  await reply.hover();
  await made.click();
  await expect(dialog.locator("li")).toHaveCount(2);
  await dialog.getByRole("button", { name: "Delete these too" }).click();
  await expect(dialog).toHaveCount(0);
  await reply.hover();
  await made.click();
  await expect(dialog).toContainText("Goober knows of no other text");
  await dialog.getByRole("button", { name: "Close" }).click();
  expect((await ws.call("message.get", { id: note.id })).body).toBe("purged");
  await expect(messages(page).last()).toContainText("was deleted for good");
  expect(await page.content()).not.toContain(canary);
  await expect.poll(() => filesWith(ws.goober.dir, canary)).toEqual([]);
});

test("provider_notice: what was said goes to another provider, and that is said before", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const notice = bar(page, "provider");
  await field(page).fill("@finch hello");
  // Nothing was said yet that could go anywhere.
  await expect(notice).toHaveCount(0);
  await ws.script([{ text: ["Hello"] }]);
  await send(page, "Hello");
  await ws.quiet(session);
  await field(page).fill("And you?");
  await expect(notice).toHaveCount(0);
  await field(page).fill("And you, @finch?");
  await expect(notice).toContainText(
    /Finch.* answers through Fireworks\. Everything said here so far goes there too/,
  );
  expect(await ws.requests()).toHaveLength(1);
  await ws.script([{ text: ["Hi"] }], "fireworks");
  await send(page, "And you, @finch?");
  await ws.quiet(session);
  await field(page).fill("@finch again");
  await expect(notice).toHaveCount(0);
});

test("add_agent: one who joins later reads it all, and another provider is named first", async ({
  ws,
}) => {
  const { margo, finch, project } = await ws.talk();
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Two of us",
    agents: [margo],
  });
  const page = await open(ws, session);
  const header = page.locator(".session-header");
  await expect(header.getByRole("listitem")).toHaveCount(1);
  await ws.script([{ text: ["Hello"] }]);
  await send(page, "Hello");
  await ws.quiet(session);

  await header.getByRole("button", { name: "Add agent" }).click();
  const form = page.getByRole("form", { name: "Add an agent to this session" });
  const who = form.getByRole("combobox", { name: "Who joins" });
  await expect(who).toBeFocused();
  // A name is set apart, so that its direction cannot turn the rest around.
  await expect(who.getByRole("option")).toHaveText([/^.?Finch.?, @finch$/]);
  await form.getByRole("button", { name: "Add" }).click();
  await expect(form).toHaveCount(0);
  await expect(header.getByRole("listitem")).toHaveCount(2);
  // Said before Finch can answer, and Finch was asked nothing.
  const joined = bar(page, "joined");
  await expect(joined).toContainText(
    /Finch.* answers through Fireworks, which has had nothing of this session yet\. .* Until now it went to Anthropic\./,
  );
  expect(await ws.requests()).toHaveLength(1);
  expect((await ws.call("session.get", { id: session })).agents).toEqual([
    margo,
    finch,
  ]);
  // The composer says it too, for whoever is asked through Fireworks first.
  await field(page).fill("And you, @finch?");
  await expect(bar(page, "provider")).toContainText(
    /answers through Fireworks/,
  );
  await ws.script([{ text: ["I read it all"] }], "fireworks");
  await send(page, "And you, @finch?");
  await ws.quiet(session);
  await expect(messages(page).last()).toContainText("I read it all");
  const asked = JSON.stringify(await ws.requests());
  expect(asked).toContain("Hello");
  // It has had all of it now, so the notice isn't true any more.
  await expect(joined).toHaveCount(0);

  // With nobody left to add, the button says so.
  await header.getByRole("button", { name: "Add agent" }).click();
  await expect(
    page.getByText("Every agent takes part here already."),
  ).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(header.getByRole("button", { name: "Add agent" })).toBeFocused();
});

test("notes: what the app says in between is not from an agent", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ws.call("profile.update", { about: "Something new about me." });
  const back = { text: ["@finch what do you say?"] };
  await ws.script([back, back, back]);
  const forth = { text: ["@margo no, you"] };
  await ws.script([forth, forth, forth], "fireworks");
  await send(page, "Discuss");
  await ws.quiet(session);
  const notes = page.locator("[data-note]");
  await expect(notes).toHaveText([
    "The agents here were told what you have changed about yourself.",
    /did not reply again\. An agent can reply 2 times/,
  ]);
  await expect(page.locator('[data-author="agent"]')).toHaveCount(4);
  await expect(notes.getByRole("button")).toHaveCount(0);
});

test("short_reply_says_why: one that used up its length says so, and can go on", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const end = (reply = messages(page).last()) => reply.locator(".end");
  await ws.script([{ text: ["Normal"] }]);
  await send(page, "One");
  await ws.quiet(session);
  await expect(messages(page).last()).toContainText("Normal");
  await expect(end()).toHaveCount(0);
  await ws.script([{ text: ["Hm"], stop: "max_tokens" }]);
  await send(page, "Two");
  await ws.quiet(session);
  await expect(end()).toContainText("used up the longest reply allowed");
  const short = messages(page).last();
  await ws.script([{ text: ["x ".repeat(300)], stop: "max_tokens" }]);
  await end()
    .getByRole("button", { name: /^Ask .*Margo.* to go on$/ })
    .click();
  // It is quiet before the click as well.
  await expect(page.getByText("Please go on.")).toBeVisible();
  await expect(page.locator("[data-unsent]")).toHaveCount(0);
  const { messages: all } = await ws.quiet(session);
  expect(all.at(-2)?.body).toEqual({ text: "@margo Please go on." });
  await expect(end()).toHaveText(
    /The reply stopped at the longest one allowed/,
  );
  // An offer from before is none any more.
  await expect(messages(page).filter({ hasText: "Hm" })).toHaveCount(1);
  await expect(short.getByRole("button", { name: /^Ask/ })).toHaveCount(1);
});

test("ends: each bad end says why and what can be done", async ({ ws }) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const end = messages(page).last().locator(".end");
  const alone = { some: "The reply broke off.", none: "could not answer." };
  for (const [reply, words, way] of [
    [{ error: { code: "auth" } }, "refused this key", "Models and keys"],
    [
      { error: { code: "model_not_found" } },
      "There is no such model",
      "Change the model",
    ],
    [{ error: { code: "provider_failed", status: 503 } }, "(503)", "Ask"],
    [{ error: { code: "unreachable" } }, "Are you online", "Ask"],
    [{ text: ["Half"], error: { code: "interrupted" } }, "hung up", "Ask"],
    [{ text: ["No"], stop: "refusal" }, "declined to go on", undefined],
  ] as const) {
    await ws.script([reply]);
    await send(page, "Try");
    await ws.quiet(session);
    await expect(end).toContainText(words);
    if ("error" in reply)
      await expect(end).toContainText(
        "text" in reply ? alone.some : alone.none,
      );
    if (way)
      await expect(end.locator(".buttons > *").first()).toContainText(way);
    else await expect(end.locator(".buttons > *")).toHaveCount(0);
  }
  expect(await violations(page)).toEqual([]);
  // With a time it counts down, and then says that it is over.
  await ws.script([{ error: { code: "rate_limited", retry_after_ms: 3_000 } }]);
  await send(page, "Try");
  await expect(end).toContainText(/again in 0:0\d/);
  await expect(end).toContainText("It takes requests again now.");
  await ws.script([{ text: ["Here I am"] }]);
  await end.getByRole("button", { name: /^Ask .*Margo.* again$/ }).click();
  await expect(messages(page).last()).toContainText("Here I am");
});

test("sending: nothing is lost or sent twice when the engine goes away", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const unsent = page.locator("[data-unsent]");
  const mine = async () =>
    (await ws.call("message.list", { session_id: session })).waiting
      .concat((await ws.call("message.list", { session_id: session })).messages)
      .filter(({ author }) => author === "user")
      .map(({ body }) => body !== "purged" && body?.text);

  // It stops before it has read the message, and dies like that.
  const pid = (await ws.goober.enginePid()) as number;
  process.kill(pid, "SIGSTOP");
  await write(page, "Into the void");
  await expect(unsent).toContainText("on its way");
  await field(page).fill("Meanwhile");
  process.kill(pid, "SIGKILL");
  await expect(unsent).toContainText("did not arrive");
  await expect(unsent).toContainText("Into the void");
  // What was being written is still there.
  await expect(field(page)).toHaveValue("Meanwhile");
  await ws.goober.connected();
  expect(await mine()).toEqual([]);
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["Got it"] }]);
  await unsent.getByRole("button", { name: "Send again" }).click();
  await expect(messages(page).last()).toContainText("Got it");
  await expect(unsent).toHaveCount(0);
  expect(await mine()).toEqual(["Into the void"]);
  // It went with an id of its own, so that sending it again stores it once.
  const ids = execFileSync("sqlite3", [
    "-readonly",
    join(ws.goober.dir, "goober.db"),
    "SELECT count(*) FROM message WHERE author = 'user' AND client_id IS NOT NULL",
  ]);
  expect(ids.toString().trim()).toBe("1");

  // One that the engine refuses can be changed.
  await ws.call("session.close", { id: session });
  await expect(page.getByText("This session is closed")).toBeVisible();
  await expect(field(page)).toHaveCount(0);
  await page.getByRole("button", { name: "Open again" }).click();
  await expect(field(page)).toHaveValue("Meanwhile");
});

test("sending: an answer that never came is looked for", async ({ ws }) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ws.script([{ text: ["Written"], open: true }]);
  await send(page, "Wait for me");
  await expect(messages(page).last()).toContainText("Written");
  // The page goes away while the engine has the message and no page the answer.
  await page.evaluate((session) => {
    localStorage.setItem(
      `goober.outbox/${session}`,
      JSON.stringify([
        {
          key: "a",
          text: "Wait for me",
          at: Date.now() - 1_000,
          state: "sending",
          page: "a page that is gone",
          before: [],
        },
        {
          key: "b",
          text: "Never arrived",
          at: Date.now(),
          state: "sending",
          page: "a page that is gone",
          before: [],
        },
      ]),
    );
  }, session);
  await page.reload();
  const unsent = page.locator("[data-unsent]");
  await expect(unsent).toHaveCount(1);
  await expect(unsent).toContainText("Never arrived");
  await expect(unsent).toHaveAttribute("data-unsent", "failed");
  await unsent.getByRole("button", { name: "Edit" }).click();
  await expect(field(page)).toHaveValue("Never arrived");
  await expect(unsent).toHaveCount(0);
});

test("drafts: one is there again until it is sent, also after the app was quit or was killed", async ({
  ws,
}) => {
  const { session, project } = await ws.talk();
  const { id: other } = await ws.call("session.create", {
    project_id: project,
  });
  let page = await open(ws, session);
  const draft = "draft-9b27e1 of something";
  await field(page).fill(draft);
  await open(ws, other);
  await expect(field(page)).toHaveValue("");
  await page.reload();
  await open(ws, session);
  await expect(field(page)).toHaveValue(draft);

  // A window that is closed and opened again.
  const { app } = ws.goober;
  const address = new URL(page.url()).hash;
  await page.close();
  const [again] = await Promise.all([
    app.waitForEvent("window"),
    app.evaluate(({ app }) => app.emit("activate")),
  ]);
  page = again;
  ws.goober.page = again;
  await ws.goober.connected();
  await page.evaluate((address) => {
    location.hash = address;
  }, address);
  await expect(field(page)).toHaveValue(draft);

  // The app is quit, a moment after the last key.
  await field(page).fill(`${draft} new`);
  await ws.restart();
  page = await open(ws, session);
  await expect(field(page)).toHaveValue(`${draft} new`);
  // The page still keeps nothing on the drive. The engine does.
  const files = await filesWith(ws.goober.dir, "draft-9b27e1");
  for (const file of files) expect(file).toMatch(/goober\.db(-wal)?$/);

  // It takes another way out, so nobody tells the engine. That is a second behind.
  await field(page).fill(`${draft} newer`);
  const copies = async () => {
    const { items } = await ws.call("unsent.list", {});
    return items.map(({ text }) => text);
  };
  await expect.poll(copies).toEqual([`${draft} newer`]);
  const gone = ws.goober.app.waitForEvent("close");
  ws.goober.app.process().kill("SIGKILL");
  await gone;
  await ws.goober.stopEngine("SIGKILL");
  await ws.launch();
  page = await open(ws, session);
  await expect(field(page)).toHaveValue(`${draft} newer`);

  // Sending takes it away. The key that the test had set went with the engine.
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["ok"] }]);
  await field(page).press("Enter");
  await expect(page.locator("[data-unsent]")).toHaveCount(0);
  await ws.quiet(session);
  await page.reload();
  await expect(field(page)).toHaveValue("");
  await expect.poll(copies).toEqual([]);
  // So does emptying the field.
  await field(page).fill("Never mind");
  await expect.poll(copies).toEqual(["Never mind"]);
  await field(page).fill("");
  await ws.restart();
  page = await open(ws, session);
  await expect(field(page)).toHaveValue("");
  expect(await copies()).toEqual([]);
});

test("left waiting: after the engine has ended the user decides", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ws.script([{ text: ["Never finished"], open: true }]);
  await send(page, "Tell me");
  await expect(messages(page).last()).toContainText("Never finished");
  await send(page, "And then this");
  await expect(page.locator("[data-queued]")).toBeVisible();
  await ws.goober.stopEngine("SIGKILL");
  await ws.goober.connected();
  const left = bar(page, "left-waiting");
  await expect(left).toContainText("A message is still waiting");
  await expect(messages(page).last()).toContainText(
    "Goober's engine ended while",
  );
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["Now then"] }]);
  await left.getByRole("button", { name: "Send now" }).click();
  await expect(messages(page).last()).toContainText("Now then");
  await expect(left).toHaveCount(0);
  // The button is gone, and the keyboard is where the next message begins.
  await expect(field(page)).toBeFocused();
});

test("reading: the view goes along with the end, and only with the end", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const long = Array.from({ length: 60 }, (_, i) => `Line ${i}`).join("\n\n");
  await ws.script([{ text: [long] }]);
  await send(page, "A long one");
  await ws.quiet(session);
  await expect(messages(page).last()).toContainText("Line 59");
  const log = page.getByRole("region", { name: /^What was said/ });
  const left = () =>
    log.evaluate((log) =>
      // Less than a pixel can be left over.
      Math.floor(Math.abs(log.scrollHeight - log.clientHeight - log.scrollTop)),
    );
  await expect.poll(left).toBe(0);
  const toEnd = page.getByRole("button", { name: "Go to the end" });
  await expect(toEnd).toHaveCount(0);

  // While it is being written the end stays in view.
  await ws.script([{ text: [long], open: true }]);
  await send(page, "Another one");
  await expect(messages(page).last()).toContainText("Line 59");
  await expect.poll(left).toBe(0);

  // Somebody who reads something further up stays there, whatever comes.
  await log.hover();
  await page.mouse.wheel(0, -900);
  await expect(toEnd).toBeVisible();
  const seen = () =>
    log.evaluate((log) => {
      const edge = log.getBoundingClientRect().top;
      const all = [...log.querySelectorAll(".text p")];
      const first = all.find((p) => p.getBoundingClientRect().top > edge);
      return [
        first?.textContent,
        Math.round((first?.getBoundingClientRect().top ?? 0) - edge),
      ];
    });
  /** Scrolling goes on for several frames. */
  const still = () =>
    expect(async () => {
      const now = await seen();
      await page.evaluate(() => new Promise((done) => setTimeout(done, 150)));
      expect(await seen()).toEqual(now);
    }).toPass();
  await still();
  let before = await seen();
  await ws.more({ text: ["\n\nMore\n\n", long], open: true });
  await expect(messages(page).last()).toContainText("More");
  expect(await seen()).toEqual(before);
  await ws.more({ text: ["\n\nThe very end"] });
  await ws.quiet(session);
  await expect(messages(page).last()).toHaveAttribute("data-state", "complete");
  expect(await seen()).toEqual(before);

  // The first step up counts, however small. The next piece does not undo it.
  await toEnd.click();
  await expect.poll(left).toBe(0);
  await ws.script([{ text: ["Once more"], open: true }]);
  await send(page, "And again");
  await expect(messages(page).last()).toContainText("Once more");
  await expect.poll(left).toBe(0);
  await log.evaluate((log) => {
    log.scrollTop -= 4;
  });
  await expect(toEnd).toBeVisible();
  await ws.more({ text: ["\n\nand more"], open: true });
  await expect(messages(page).last()).toContainText("and more");
  expect(await left()).toBeGreaterThan(4);
  // Nor does it stop a movement that has only begun.
  for (const key of ["Home", "PageUp"]) {
    await toEnd.click();
    await expect.poll(left).toBe(0);
    await log.focus();
    await still();
    const down = page.keyboard.press(key);
    await ws.more({ text: ["\n\na piece", "\n\nand one"], open: true });
    await down;
    await expect(toEnd).toBeVisible();
    // How far it gets is for the browser, which can end it when the text grows.
    // On a slow machine it begins later than `still` waits for.
    await expect.poll(left).toBeGreaterThan(8);
    await still();
    expect(await left()).toBeGreaterThan(8);
  }
  await ws.more({ text: ["."] });
  await ws.quiet(session);
  await log.hover();
  await page.mouse.wheel(0, -900);
  await expect.poll(left).toBeGreaterThan(500);
  await still();
  before = await seen();

  // Going somewhere else and back leads to the same place.
  await ws.open("agents");
  await ws.open("projects", "session", session);
  await expect.poll(seen).toEqual(before);
  await toEnd.click();
  await expect.poll(left).toBe(0);
  await expect(toEnd).toHaveCount(0);
  // Back at the end it goes along again, and so it does after sending.
  await page.mouse.wheel(0, -900);
  await expect(toEnd).toBeVisible();
  await ws.script([{ text: ["Short"] }]);
  await send(page, "Once more");
  await expect(messages(page).last()).toContainText("Short");
  await expect.poll(left).toBe(0);
});

test("spoken: a reply is read out once, when it is there", async ({ ws }) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await page.evaluate(() => {
    const heard: string[] = [];
    Object.assign(window, { heard });
    // Everything that a screen reader says by itself.
    for (const region of document.querySelectorAll("[role=status]"))
      new MutationObserver(() => heard.push(region.textContent ?? "")).observe(
        region,
        { childList: true, subtree: true, characterData: true },
      );
  });
  await ws.script([{ text: ["One "], open: true }]);
  await send(page, "Speak");
  for (const word of ["two ", "three ", "four"]) {
    await expect(messages(page).last()).toContainText(/One/);
    await ws.more({ text: [word], open: word !== "four" });
  }
  await ws.quiet(session);
  const heard = () =>
    page.evaluate(() =>
      (window as unknown as { heard: string[] }).heard.filter(
        (each) => each !== "",
      ),
    );
  await expect.poll(heard).toContain("Margo says: One two three four");
  expect((await heard()).filter((each) => each.includes("One"))).toHaveLength(
    1,
  );
  expect(await heard()).toContain("Margo is writing.");
  // Nothing in the conversation is live by itself.
  await expect(
    page.locator(".talk").locator("[aria-live], [role=log], [role=status]"),
  ).toHaveCount(0);
  await expect(said(page)).toHaveCount(1);
});

test("a11y: every state by keyboard, narrow, and with large text", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const rich =
    "# A heading\n\nText with `code` and a [link](https://example.com).\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] done\n\n```js\nlet x = 1;\n```\n\n" +
    "long".repeat(60);
  await ws.script([
    { text: [rich] },
    { error: { code: "auth" } },
    { text: ["Writing"], open: true },
  ]);
  await send(page, "@margo a lot");
  await send(page, "@margo and fail");
  await send(page, "@margo and wait");
  await send(page, "Waits");
  await expect(messages(page).last()).toContainText("Writing");
  for (const [width, height, scale] of [
    [1440, 900, 1],
    [480, 600, 1],
    [860, 500, 1],
    [1440, 900, 2],
    [720, 450, 2],
  ] as const) {
    await page.setViewportSize({ width, height });
    await page.evaluate((scale) => {
      const { style } = document.documentElement;
      style.setProperty("--text-scale", String(scale));
    }, scale);
    const where = `${width} x${scale}`;
    expect(await violations(page), where).toEqual([]);
    const wide = await page.evaluate(() =>
      [
        document.documentElement,
        ...document.querySelectorAll(
          ".screen, .log, .talk-end, .session-header",
        ),
      ]
        .filter((each) => each.scrollWidth > each.clientWidth)
        .map((each) => `${each.className} ${each.scrollWidth}`),
    );
    expect(wide, where).toEqual([]);
    // Something can be read, and something can be written.
    const heights = await page.evaluate(() =>
      [".log", "textarea"].map(
        (name) => document.querySelector(name)?.clientHeight ?? 0,
      ),
    );
    expect(Math.min(...heights), where).toBeGreaterThan(15);
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() =>
    document.documentElement.style.removeProperty("--text-scale"),
  );
  await expectReachable(page);
  // Nothing moves by itself.
  expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
});
