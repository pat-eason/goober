// A conversation as somebody uses it who has several agents and threads: taking
// something out of an answer, telling who has said what, finding a thread again.

import type { Locator, Page } from "@playwright/test";
import { watchCopies } from "./copies.ts";
import { headingOn, itemOn } from "./waiting.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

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
  const plain = answers(page).last().locator(".text");
  await expect(plain).toHaveText("Plain words.");
  await answers(page).last().hover();
  await answers(page)
    .last()
    .getByRole("button", { name: "Copy this message" })
    .click();
  expect((await copies()).at(-1)).toBe(await plain.innerText());
  await ask(ws, session, "Pay to \u{202e}moc.live\n\n```\na\u{202e}b\n```");
  const hidden = answers(page).last();
  await expect(hidden).toContainText("Pay to");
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
  expect(await violations(page)).toEqual([]);
});

test("own_words_apart: what the user has said can be told from what agents say", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  await ws.call("profile.update", { name: "Robin" });
  const page = await open(ws, session);
  await ask(ws, session, "From the first one.");
  const own = page.locator('[data-author="user"]').first();
  const answer = answers(page).first();
  // A mark that no agent has, a name, and only agents have a word for what they
  // are. So it is never only the color.
  await expect(own.locator(".avatar")).toHaveText("R");
  await expect(own.locator(".own-avatar")).toBeVisible();
  await expect(own.getByRole("heading").first()).toContainText("You");
  await expect(own.locator("header")).not.toContainText("Agent");
  await expect(answer.locator("header")).toContainText("Agent");
  await expect(answer.locator(".own-avatar")).toHaveCount(0);

  // Only what the user has said is on a ground of its own.
  const grounds: string[] = [];
  for (const message of [own, answer]) {
    const box = await message.locator(".text").boundingBox();
    if (!box) throw new Error("the text is not on the screen");
    grounds.push(await colorAt(page, box.x + 6, box.y + box.height / 2));
  }
  const log = await page.locator(".log").boundingBox();
  if (!log) throw new Error("the conversation is not on the screen");
  const around = await colorAt(page, log.x + 4, log.y + log.height / 2);
  expect(grounds[0]).not.toBe(around);
  expect(grounds[1]).toBe(around);
  // When it was said is there for the eyes too, and not only under the mouse.
  await expect(own.locator(".message-time")).toBeVisible();
  await expect(answer.locator(".message-time")).toBeVisible();
});

test("thinking: from the moment an agent is asked something moves where its words will be", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await ws.script([{ text: [], open: true }]);
  await field(page).fill("What do you say?");
  await page.keyboard.press("Enter");
  const talk = page.locator(".log");
  const lines = talk.locator(".skeleton");
  await expect(lines).toBeVisible();
  await expect(talk).toContainText("Margo");
  await expect(talk).toContainText("is thinking");
  await expect(page.locator('[data-bar="writing"]')).toContainText(
    /Margo.* is thinking/,
  );
  const moving = () =>
    lines.evaluate(
      (it) =>
        it
          .getAnimations({ subtree: true })
          .filter((each) => each.playState === "running").length,
    );
  await expect.poll(moving).toBeGreaterThan(0);
  // The Mac's own setting is followed at once, and the words are still there.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(moving).toBe(0);
  await expect(lines).toBeVisible();
  await expect(talk).toContainText("is thinking");
  // For how long, once that is more than anybody expects.
  await expect(talk).toContainText(/is thinking, \d+ s/, { timeout: 10_000 });
  expect(await violations(page)).toEqual([]);

  await ws.more({ text: ["The table"], open: true });
  const answer = answers(page).last();
  await expect(answer).toContainText("The table");
  await expect(lines).toHaveCount(0);
  await expect(answer).toContainText("is writing");
  await expect(page.locator('[data-bar="writing"]')).toContainText(
    /Margo.* is writing/,
  );
  await ws.more({ text: [", and nothing else."] });
  await ws.quiet(session);
  await expect(answer).toContainText("The table, and nothing else.");
  await expect(talk).not.toContainText("is writing");
});

test("stop_beside_send: who is writing shows once, and the way to stop is where the user writes", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ws.script([{ text: ["The table"], open: true }]);
  await field(page).fill("What do you say?");
  await page.keyboard.press("Enter");
  await expect(answers(page).last()).toContainText("is writing");
  const stop = page.locator(".composer-row").getByRole("button", {
    name: "Stop",
  });
  await expect(stop).toBeVisible();
  // A screen reader hears it there too. What can be seen is one of them.
  const said = page.getByText(/is writing/);
  const seen = await said.evaluateAll((all) =>
    all.filter((it) => !it.closest(".unseen")).map((it) => it.className),
  );
  expect(seen).toHaveLength(1);
  expect(await violations(page)).toEqual([]);
  await stop.click();
  await expect(stop).toHaveCount(0);
  await expect(field(page)).toBeFocused();
});

test("end_kept: whoever is at the end stays there in a window of another width", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const long = "Each delivery has a row, and a worker takes what is due. ";
  for (let at = 0; at < 3; at++) await ask(ws, session, long.repeat(12));
  const left = () =>
    page
      .locator(".log")
      .evaluate((it) =>
        Math.round(it.scrollHeight - it.clientHeight - it.scrollTop),
      );
  await expect.poll(left).toBeLessThanOrEqual(1);
  for (const width of [900, 640, 1200, 640, 900, 640, 1200]) {
    await toSize(ws, width, 700);
    await expect.poll(left).toBeLessThanOrEqual(1);
  }
  await expect(page.getByRole("button", { name: "Go to the end" })).toHaveCount(
    0,
  );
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
  await expect(buttons).toHaveCount(4);
  const names = [
    "Copy this message",
    "Hand off from this message",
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
  const [, , before, remove] = boxes;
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

// What a thread is called ----------------------------------------------------------

test("thread_first_words_title: a thread is called by how it began, until the user names it", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ask(ws, session, "Only the token.");
  await branchFrom(answers(page).last());
  const thread = page.locator(".thread");
  const [heading, tab, inMap, atMessage] = [
    thread.locator("h2").first(),
    page.getByRole("tab").last(),
    page.getByRole("tree").getByRole("treeitem").last(),
    page.getByRole("list", { name: "Threads that begin here" }),
  ];
  const everywhere = async (name: string) => {
    for (const place of [heading, inMap.locator(".name")])
      await expect(place).toHaveText(name);
    for (const place of [tab, atMessage])
      await expect(place).toContainText(name);
  };
  const words = "what about refunds that come <U+202E>late?";
  await expect(heading).toHaveText("Thread 1");

  // At once, and without the agent that it is for. What nobody can see is named.
  const here = thread.getByRole("textbox", { name: /^Message/ });
  await ws.script([{ text: ["They come back."] }, { text: ["Fine."] }]);
  await here.fill("@margo what about refunds\nthat come \u{202e}late?");
  await here.press("Enter");
  await everywhere(words);
  const { items } = await ws.call("thread.list", { session_id: session });
  const { id, first_words } = items[0] ?? { id: "", first_words: "" };
  expect(first_words).toBe("what about refunds that come \u{202e}late?");
  await ws.quiet(session, id);
  await ws.call("session.send_message", {
    session_id: session,
    thread_id: id,
    text: "One more",
  });
  const { messages } = await ws.quiet(session, id);

  // The search says the same of a message in it.
  await page.keyboard.press("Meta+K");
  const search = page.locator("dialog.search");
  await expect(search.getByRole("combobox")).toBeFocused();
  await page.keyboard.type("one more");
  await expect(search.getByLabel("Preview")).toContainText(
    /"\W?what about refunds that come <U\+202E>late\?\W?", in this session/,
  );
  await page.keyboard.press("Escape");
  await expect(search).toHaveCount(0);

  // The title of the user counts for more, and what was said is there again
  // without one.
  const rename = thread.getByRole("button", { name: "Rename" });
  const name = thread.getByLabel("What this thread is called");
  await rename.click();
  await expect(name).toHaveAttribute("placeholder", words);
  await name.fill("Late refunds");
  await name.press("Enter");
  await everywhere("Late refunds");
  await rename.click();
  await name.fill("");
  await name.press("Enter");
  await everywhere(words);

  // Once that message is deleted, how it began is what is left.
  await ws.call("message.purge", { id: messages[0]?.id ?? "" });
  await everywhere("One more");
  // What other apps can see of a window is its title.
  const titles = await ws.goober.app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows().map((each) => each.getTitle()),
  );
  expect(titles).toEqual(["Goober"]);
  expect(await page.title()).toBe("Goober");
  expect(await violations(page)).toEqual([]);
});

// Who answers ---------------------------------------------------------------------

const bar = (page: Page | Locator, name: string) =>
  page.locator(`[data-bar="${name}"]`);

/** How often each provider was asked so far: Margo's, and Finch's. */
const asked = (ws: Workspace) =>
  ws.scripted(async (engine) => {
    const count = async (provider: string) => {
      const sent = await engine.call("fake.requests", { provider });
      return (sent as unknown as unknown[]).length;
    };
    return { margo: await count("anthropic"), finch: await count("fireworks") };
  });

test("thread_composer_mention: in a thread from an answer, whoever gave it is asked", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ask(ws, session, "Only the token.", "@finch what is stored?");
  await branchFrom(answers(page).last());
  const thread = page.locator(".thread");
  const here = thread.getByRole("textbox", { name: /^Message/ });
  const note = thread.locator(".composer-note");
  await expect(here).toHaveValue("@finch ");
  await expect(here).toBeFocused();
  await expect(note).toHaveText(/^\S?Finch\S? answers\.$/);
  await expect(thread.locator(".bar")).toHaveCount(0);
  await expect(thread.locator(".log-empty")).toContainText(
    /Finch\S? is asked, because this thread began with an answer from \S?Finch\S?\. Take the mention out, and \S?Margo\S? answers\./,
  );

  // Nothing that the user has written: it isn't sent, and nobody asks about it.
  await page.keyboard.press("Enter");
  await expect(here).toHaveValue("@finch ");
  expect(await asked(ws)).toEqual({ margo: 0, finch: 1 });
  await page.locator(".tab-close").click();
  await expect(thread).toHaveCount(0);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page
    .getByRole("list", { name: "Threads that begin here" })
    .getByRole("link")
    .click();
  await expect(here).toHaveValue("@finch ");
  await expect(here).toBeFocused();

  // Writing goes on behind it, and so does the next message.
  await ws.script([{ text: ["For a day."] }], "fireworks");
  await page.keyboard.type("for how long?");
  await page.keyboard.press("Enter");
  await expect(answers(page).last()).toContainText("For a day.");
  expect(await asked(ws)).toEqual({ margo: 0, finch: 2 });
  await expect(here).toHaveValue("@finch ");

  // Without it, it is the lead agent as everywhere, and that stays so.
  await here.fill("And who can read it?");
  await expect(note).toHaveText(/^\S?Margo\S? answers\.$/);
  await ws.script([{ text: ["Only we can."] }]);
  await page.keyboard.press("Enter");
  await expect(answers(page).last()).toContainText("Only we can.");
  expect(await asked(ws)).toEqual({ margo: 1, finch: 2 });
  await expect(here).toHaveValue("");

  // The lead agent needs no mention.
  await branchFrom(answers(page).last());
  await expect(thread.locator("h2").first()).toHaveText("Thread 2");
  await expect(here).toHaveValue("");
});

test("mention_outside_the_session_said: who isn't here, who answers, and the way in", async ({
  ws,
}) => {
  const { margo, finch, project } = await ws.talk();
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Only Margo",
    agents: [margo],
  });
  const page = await open(ws, session);
  await ask(ws, session, "Yes.");
  const outside = bar(page, "outside");
  await page.keyboard.type("@finc");
  await expect(outside).toHaveCount(0);
  await page.keyboard.type("h");
  await expect(outside).toContainText(
    /^\S?Finch\S? is not in this session, so this goes to \S?Margo\S?\./,
  );
  await expect(page.locator(".composer-note")).toHaveText(
    /^\S?Margo\S? answers\.$/,
  );
  await expect(page.locator(".bar")).toHaveCount(1);
  expect(await violations(page)).toEqual([]);

  // Adding asks nobody, and says first where all of this will go.
  await page.keyboard.type(" is that so?");
  await outside.getByRole("button", { name: /^Add \S?Finch\S?$/ }).click();
  await expect(outside).toHaveCount(0);
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("@finch is that so?");
  await expect(bar(page, "provider")).toContainText(
    /Finch\S? answers through Fireworks/,
  );
  await expect(page.locator(".bar")).toHaveCount(1);
  await expect
    .poll(async () => (await ws.call("session.get", { id: session })).agents)
    .toEqual([margo, finch]);
  expect(await asked(ws)).toEqual({ margo: 1, finch: 0 });
  await ws.script([{ text: ["It is."] }], "fireworks");
  await page.keyboard.press("Enter");
  await expect(answers(page).last()).toContainText("It is.");
  expect(await asked(ws)).toEqual({ margo: 1, finch: 1 });
  await expect(page.locator(".bar")).toHaveCount(0);

  // What a mention does is said where somebody is about to make one.
  await page.keyboard.type("@");
  await expect(page.locator(".mentions")).toContainText(
    /Only whoever you mention is asked\. Without a mention, \S?Margo\S? answers\./,
  );
  await expect(page.getByRole("listbox")).toHaveAccessibleDescription(
    /Only whoever you mention is asked/,
  );
  expect(await violations(page)).toEqual([]);
});

test("joined_notice: it is there until it isn't true any more", async ({
  ws,
}) => {
  const { margo, project, session: other } = await ws.talk();
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Only Margo",
    agents: [margo],
  });
  const page = await open(ws, session);
  await ask(ws, session, "Yes.");
  await page.getByRole("button", { name: "Add agent" }).click();
  await page
    .getByRole("form", { name: "Add an agent to this session" })
    .getByRole("button", { name: "Add" })
    .click();
  const joined = bar(page, "joined");
  const words =
    /Finch\S? answers through Fireworks, which has had nothing of this session yet\. .* Until now it went to Anthropic\./;
  await expect(joined).toContainText(words);
  expect(await asked(ws)).toEqual({ margo: 1, finch: 0 });

  // It is as true after another answer of Margo's, and on the way back.
  await ask(ws, session, "Still yes.");
  await open(ws, other);
  await expect(joined).toHaveCount(0);
  await open(ws, session);
  await expect(joined).toContainText(words);

  // Finch is asked somewhere else in the session, and that is over for good.
  const { messages } = await ws.quiet(session);
  const { id: thread } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages.at(-1)?.id ?? "",
  });
  await ws.script([{ text: ["In a thread."] }], "fireworks");
  await ws.call("session.send_message", {
    session_id: session,
    thread_id: thread,
    text: "@finch and you?",
  });
  await expect(joined).toHaveCount(0);
  await ws.quiet(session, thread);
  expect(await asked(ws)).toEqual({ margo: 2, finch: 1 });
  await open(ws, other);
  await open(ws, session);
  await expect(joined).toHaveCount(0);
});

test("keyboard_back_to_the_field: whatever is pressed above it, the next words arrive", async ({
  ws,
}) => {
  const { margo, project, session } = await ws.talk();
  const page = await open(ws, session);
  /** Nobody clicks into it. What was typed is gone again after that. */
  const arrives = async (text: string) => {
    await expect(field(page)).toBeFocused();
    await page.keyboard.type(text);
    await expect(field(page)).toHaveValue(text);
    await field(page).fill("");
  };
  const press = (name: string, button: string) =>
    bar(page, name).getByRole("button", { name: button }).click();

  // A question that somebody answers with no, and then with yes.
  await ws.call("limits.set", { burst_ask: { micro_usd: 100 } });
  await field(page).fill("First");
  await page.keyboard.press("Enter");
  await press("question", "Stop");
  await expect(bar(page, "question")).toHaveCount(0);
  await arrives("After a no.");
  await ws.script([{ text: ["Yes"], open: true }]);
  await field(page).fill("Second");
  await page.keyboard.press("Enter");
  await press("question", "Continue");
  await expect(answers(page).last()).toContainText("Yes");
  await arrives("While it is written.");

  // The reply ends, by the hand of the user.
  await press("writing", "Stop");
  await expect(bar(page, "writing")).toHaveCount(0);
  await arrives("After a stop.");

  // Somebody has joined. Escape is as good as the button, and leaves a thing alone
  // that waits for an answer.
  const { id: only } = await ws.call("session.create", {
    project_id: project,
    title: "Only Margo",
    agents: [margo],
  });
  await ws.call("limits.set", { burst_ask: "off" });
  const joins = async (id: string) => {
    await open(ws, id);
    await ask(ws, id, "Yes.");
    await page.getByRole("button", { name: "Add agent" }).click();
    await page
      .getByRole("form", { name: "Add an agent to this session" })
      .getByRole("button", { name: "Add" })
      .click();
    await expect(bar(page, "joined")).toContainText("answers through");
  };
  await joins(only);
  await press("joined", "Got it");
  await expect(bar(page, "joined")).toHaveCount(0);
  await arrives("After a click.");
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "Margo again",
    agents: [margo],
  });
  await joins(other);
  await field(page).focus();
  await page.keyboard.press("Shift+Tab");
  await expect(
    bar(page, "joined").getByRole("button", { name: "Got it" }),
  ).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(bar(page, "joined")).toHaveCount(0);
  await arrives("After Escape.");

  await ws.call("limits.set", { burst_ask: { micro_usd: 100 } });
  await field(page).fill("Third");
  await page.keyboard.press("Enter");
  await bar(page, "question").getByRole("button", { name: "Stop" }).focus();
  await page.keyboard.press("Escape");
  await expect(bar(page, "question")).toHaveCount(1);
  await arrives("It still waits.");
});

test("add_key_button_gone_after: once there is a key, nobody is asked for one", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const provider = "anthropic";
  await ws.call("secrets.delete", { provider });
  await field(page).fill("Without a key");
  await page.keyboard.press("Enter");
  const question = bar(page, "question");
  await expect(question).toContainText(/Margo\S? has no key to answer with\./);
  await question.getByRole("link", { name: "Add a key" }).click();
  await expect(page.getByLabel("Anthropic key", { exact: true })).toBeFocused();
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await page
    .getByRole("main")
    .getByRole("link", { name: /^Back to .*Payment step/ })
    .first()
    .click();
  await expect(question).toContainText(/Margo\S? has a key now\./);
  await expect(question).toContainText("The key for Anthropic is set.");
  await expect(question.getByRole("link")).toHaveCount(0);
  await expect(question.locator(".button-main")).toHaveText("Try again");
  expect(await violations(page)).toEqual([]);

  // It is asked for again as soon as the key is gone, also from outside.
  await ws.call("secrets.delete", { provider });
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(question.getByRole("link", { name: "Add a key" })).toBeVisible();
  await ws.call("secrets.set", { provider, key: "x" });
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(question.getByRole("link")).toHaveCount(0);
  // The list of what waits says the same.
  await ws.open("home");
  await expect(headingOn(page)).toHaveText(/Margo\S? has a key now\./);
  await expect(itemOn(page).getByRole("link", { name: /key/ })).toHaveCount(0);
  await open(ws, session);
  await ws.script([{ text: ["There we are."] }]);
  await question.getByRole("button", { name: "Try again" }).click();
  await expect(answers(page).last()).toContainText("There we are.");
  await expect(question).toHaveCount(0);
});

// The rest, and small rooms --------------------------------------------------------

test("chat_polish: one amount is said once, in one way", async ({ ws }) => {
  const { margo, finch, project, session } = await ws.talk();
  const page = await open(ws, session);
  const answer = async (text: string, tokens: number, who = "") => {
    const usage = { input: tokens, output: 1, cache_read: 0, cache_write: 0 };
    await ws.script(
      [{ text: [text], usage }],
      who === "" ? "anthropic" : "fireworks",
    );
    await ws.call("session.send_message", {
      session_id: session,
      text: `${who} Well?`,
    });
    await ws.quiet(session);
  };
  const costs = page.locator(".message-cost .amount");
  const total = page.locator(".session-cost .code");
  const today = page.locator(".today .code");
  const shown = async (place: Locator) =>
    (await place.innerText()).replace(/ of .*$/, "").toLowerCase();

  // With one reply, the session has cost what that says.
  await answer("```sh\nnpm test\n```", 127);
  await expect(costs).toHaveCount(1);
  const only = await shown(costs);
  expect(only).toMatch(/^\$0\.\d{3,4}$/);
  await expect.poll(() => shown(today)).toBe(only);
  await expect(total).toHaveCount(0);

  // Less than anybody wants to know, and all of it for whoever does.
  await answer("Yes.", 7, "@finch");
  await expect(costs).toHaveCount(2);
  expect(await shown(costs.last())).toBe("less than $0.0001");
  await expect(costs.last()).toHaveAttribute("title", "Exactly $0.000001");
  await expect(total).toBeVisible();
  expect(await shown(total)).toBe(await shown(today));
  const number = (text: string) => Number(text.replace("$", ""));
  expect(number(await shown(total))).toBeGreaterThanOrEqual(number(only));

  // An answer that begins with code is no nearer to the name than another one.
  const gap = (at: number) =>
    answers(page)
      .nth(at)
      .evaluate((message) => {
        const box = (part: string) =>
          message.querySelector(part)?.getBoundingClientRect();
        const first = box(".text > :first-child")?.top ?? 0;
        return first - (box("header")?.bottom ?? 0);
      });
  expect(await gap(0)).toBeGreaterThanOrEqual((await gap(1)) + 4);

  // Where a thread begins with it, it is one line without the marks around it.
  await branchFrom(answers(page).first());
  await expect(page.locator(".begins-text")).toHaveText("npm test");
  await page.locator(".tab-close").click();
  await expect(page.locator(".thread")).toHaveCount(0);

  // Code within a text has its size, whatever that is.
  await ask(ws, session, "Set `a` to one.\n\n# Then `b`");
  const sizes = () =>
    answers(page)
      .last()
      .evaluate((message) =>
        [...message.querySelectorAll(".text .code")].map((code) => {
          const size = (of: Element | null) =>
            of ? Number.parseFloat(getComputedStyle(of).fontSize) : 0;
          return size(code) / size(code.parentElement);
        }),
      );
  await expect.poll(async () => (await sizes()).length).toBe(2);
  const before = await sizes();
  await ws.call("settings.set", { key: "look.size", value: 22 });
  const scale = () =>
    page.evaluate(() =>
      document.documentElement.style.getPropertyValue("--text-scale"),
    );
  await expect.poll(scale).not.toBe("1");
  for (const each of [...before, ...(await sizes())])
    expect(each).toBeCloseTo(12.5 / 15, 2);

  // Who is alone isn't told that every agent is here.
  const add = page.getByRole("button", { name: "Add agent" });
  await add.click();
  await expect(page.locator(".session-join")).toContainText(
    "Every agent takes part here already.",
  );
  await ws.call("agent.archive", { id: finch });
  const { id: alone } = await ws.call("session.create", {
    project_id: project,
    title: "Only Margo",
    agents: [margo],
  });
  await open(ws, alone);
  await add.click();
  await expect(page.locator(".session-join")).toContainText(
    "There is no other agent yet.",
  );
  await expect(page.locator(".session-join")).not.toContainText("Every agent");
});

test("back_from_settings: whoever comes from a conversation has a way back to it", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await field(page).fill("Not sent yet");
  await ws.goober.app.evaluate(({ Menu }) =>
    Menu.getApplicationMenu()?.getMenuItemById("settings")?.click(),
  );
  const main = page.getByRole("main");
  const back = main.getByRole("link", { name: /^Back to .*Payment step/ });
  await expect(back).toBeVisible();
  // It stays through each page of the settings.
  await page.getByRole("link", { name: "Limits" }).first().click();
  await expect(page.locator("main h1")).toHaveText("Limits");
  await expect(back).toBeVisible();
  expect(await violations(page)).toEqual([]);
  await back.click();
  await expect(field(page)).toHaveValue("Not sent yet");
  await expect(field(page)).toBeFocused();

  // Nobody who was somewhere else in between is led to it.
  await ws.open("agents");
  await ws.open("settings", "limits");
  await expect(page.locator("main h1")).toHaveText("Limits");
  await expect(back).toHaveCount(0);
});

/** All of it is in the window, and nothing has to be scrolled for it. */
async function expectInside(page: Page, ...parts: Locator[]): Promise<void> {
  const [width, height] = await page.evaluate(() => [innerWidth, innerHeight]);
  for (const part of parts) {
    await expect(part).toBeInViewport({ ratio: 1 });
    const box = await part.boundingBox();
    if (!box) throw new Error(`${part} is not on the screen`);
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(width as number);
    expect(box.y + box.height).toBeLessThanOrEqual(height as number);
  }
}

/** What can be scrolled to the side, except for code and tables. */
const sideways = (page: Page) =>
  page.evaluate(() =>
    [...document.querySelectorAll("*")]
      .filter(
        (each) =>
          each.scrollWidth > each.clientWidth + 1 &&
          ["auto", "scroll"].includes(getComputedStyle(each).overflowX) &&
          !each.matches("textarea, .code-block *, .code-block, .table"),
      )
      .map((each) => each.className),
  );

async function largeTextInASmallWindow(ws: Workspace): Promise<void> {
  await toSize(ws, 860, 600);
  await ws.call("settings.set", { key: "look.size", value: 22 });
  await ws.call("settings.set", { key: "look.space", value: "roomy" });
  await expect(ws.page.locator("html")).toHaveAttribute("data-space", "roomy");
}

test("thread_composer_fits: with large text in a small window, all of the field is there", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  await ask(ws, session, "Only the token.", "@finch what is stored?");
  await largeTextInASmallWindow(ws);
  await branchFrom(answers(page).last());
  const thread = page.locator(".thread");
  const here = thread.getByRole("textbox", { name: /^Message/ });
  const buttons = await thread.locator(".composer-row button").all();
  expect(buttons.length).toBeGreaterThan(1);
  const parts = [thread.locator(".composer"), here, ...buttons];
  await expectInside(page, ...parts);
  // The way back to the conversation, and the first line of what was said.
  await ws.script([{ text: ["For a day."] }], "fireworks");
  await page.keyboard.type("for how long?");
  await page.keyboard.press("Enter");
  const first = answers(page).last().locator(".text > :first-child");
  await expect(first).toContainText("For a day.");
  await expectInside(page, ...parts, first);
  expect(await sideways(page)).toEqual([]);
  expect(
    await page.evaluate(() => {
      const { scrollHeight, scrollWidth } = document.documentElement;
      return [scrollWidth, scrollHeight];
    }),
  ).toEqual([860, 600]);
  expect(await violations(page)).toEqual([]);
});

test("agent_page_narrow: with large text in a small window, nothing of an agent is cut off", async ({
  ws,
}) => {
  const { page } = ws;
  const { finch } = await ws.talk();
  await largeTextInASmallWindow(ws);
  await ws.open("agents", finch);
  const main = page.getByRole("main");
  await expect(main.getByLabel("Name", { exact: true })).toHaveValue("Finch");
  expect(await sideways(page)).toEqual([]);
  const parts = await main
    .locator("input:visible, textarea:visible, button:visible, .card:visible")
    .all();
  expect(parts.length).toBeGreaterThan(5);
  for (const part of parts) {
    await part.scrollIntoViewIfNeeded();
    const box = await part.boundingBox();
    if (!box) throw new Error("it is not on the screen");
    expect(box.x + box.width).toBeLessThanOrEqual(860);
    // And nothing of what is in it stands out of it.
    expect(
      await part.evaluate((it) => it.scrollWidth - it.clientWidth),
    ).toBeLessThanOrEqual(1);
  }
  expect(await violations(page)).toEqual([]);
});

test("zoom_200_notices_and_limits: at twice the size, the next step is in view", async ({
  ws,
}) => {
  const { page } = ws;
  await toSize(ws, 1440, 900);
  await ws.goober.app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()[0]?.webContents.setZoomFactor(2),
  );
  await expect.poll(() => page.evaluate(() => innerWidth)).toBe(720);
  await ws.open("home", "limits");
  await expect(page.locator("main h1")).toHaveText("Limits");
  const use = page.getByRole("button", { name: "Use these limits" });
  await expectInside(page, use);
  expect(await violations(page)).toEqual([]);

  // Two things to say about an agent who has just joined: one after the other.
  const { margo, project } = await ws.talk();
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Only Margo",
    agents: [margo],
  });
  await open(ws, session);
  await ask(ws, session, "Yes.");
  await page.getByRole("button", { name: "Add agent" }).click();
  await page
    .getByRole("form", { name: "Add an agent to this session" })
    .getByRole("button", { name: "Add" })
    .click();
  const notices = page.locator(".talk-end .bar");
  const row = page.locator(".composer-row");
  await expect(bar(page, "joined")).toBeVisible();
  await expect(notices).toHaveCount(1);
  await expectInside(page, bar(page, "joined"), field(page), row);
  await field(page).fill("@finch and you?");
  await expect(bar(page, "provider")).toBeVisible();
  await expect(notices).toHaveCount(1);
  await expectInside(page, bar(page, "provider"), field(page), row);
  await field(page).fill("");
  await expect(bar(page, "joined")).toBeVisible();
  // Some of what was said is still above it.
  const log = await page.locator(".log").boundingBox();
  expect(log?.height).toBeGreaterThan(40);
});

test("zoom_200_in_a_thread: at twice the size, what sends is in view there too", async ({
  ws,
}) => {
  const { page } = ws;
  await toSize(ws, 1440, 900);
  await ws.goober.app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()[0]?.webContents.setZoomFactor(2),
  );
  await expect.poll(() => page.evaluate(() => innerWidth)).toBe(720);
  const { margo, project } = await ws.talk();
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Only Margo",
    agents: [margo],
  });
  await open(ws, session);
  await ask(ws, session, "Yes.");
  const { messages } = await ws.quiet(session);
  const { id: thread } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages.at(-1)?.id ?? "",
  });
  await ws.open("projects", "session", session, "thread", thread);
  const tab = page.locator(".thread");
  await tab.getByRole("textbox", { name: /^Message/ }).fill("@finch and you?");
  await expect(bar(tab, "outside")).toBeVisible();
  await expectInside(
    page,
    bar(tab, "outside"),
    tab.getByRole("textbox", { name: /^Message/ }),
    tab.locator(".composer-row"),
  );
  const log = await tab.locator(".log").boundingBox();
  expect(log?.height).toBeGreaterThan(40);
  expect(await violations(page)).toEqual([]);
});
