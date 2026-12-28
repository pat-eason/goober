// Threads: branching off a message, the map, going from one to another, and
// putting one aside. How they end is in merge.spec.ts.

import { CHAT_LIMITS, type Thread } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { sideBySide } from "./desk.ts";
import {
  expect,
  expectReachable,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const main = (page: Page) => page.locator(".session-body > .talk");
const thread = (page: Page) => page.locator(".thread");
const tree = (page: Page) => page.getByRole("tree");
const field = (line: Locator) =>
  line.getByRole("textbox", { name: /^Message/ });
const messages = (line: Locator) => line.locator("[data-message]");

async function open(ws: Workspace, ...parts: string[]): Promise<Page> {
  await ws.open("projects", "session", ...parts);
  return ws.page;
}

/** Say something in a line and wait until the engine has it. */
async function send(line: Locator, text: string): Promise<void> {
  await field(line).fill(text);
  await field(line).press("Enter");
  await expect(line.locator("[data-unsent]")).toHaveCount(0);
}

/** The same without the app. Gives the message that came back. */
async function talk(
  ws: Workspace,
  session_id: string,
  text: string,
  reply: string,
  thread_id?: string,
): Promise<string> {
  await ws.script([{ text: [reply] }]);
  const line = thread_id ? { session_id, thread_id } : { session_id };
  await ws.call("session.send_message", { ...line, text });
  const { messages } = await ws.quiet(session_id, thread_id);
  return messages.at(-1)?.id as string;
}

const fork = (
  ws: Workspace,
  session_id: string,
  at_message_id: string,
  title?: string,
  parent_thread_id?: string,
): Promise<Thread> =>
  ws.call("thread.fork", {
    session_id,
    at_message_id,
    ...(title ? { title } : {}),
    ...(parent_thread_id ? { parent_thread_id } : {}),
  });

async function branchFrom(message: Locator): Promise<void> {
  await message.hover();
  await message
    .getByRole("button", { name: "Branch from this message" })
    .click();
}

/** The map as somebody hears it: how deep each row is, and what it says. */
const drawn = (page: Page): Promise<string[]> =>
  tree(page)
    .getByRole("treeitem")
    .evaluateAll((rows) =>
      rows.map((row) => `${row.ariaLevel} ${row.textContent}`),
    );

test("threads_fork_ui: from the main line and from a thread, and each knows all above it", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const SAID = "The `token` **only**";
  const first = await talk(ws, session, "What do we store?", SAID);
  // Said later, so nobody in the thread knows it.
  await talk(ws, session, "Something later", "Later it is");
  await branchFrom(page.locator(`[data-message="${first}"]`));
  await expect(page).toHaveURL(/\/thread\//);
  await expect(field(thread(page))).toBeFocused();
  await expect(thread(page).locator("h2").first()).toHaveText("Thread 1");
  await expect(thread(page)).toContainText(
    /Branched from .Margo. in .Payment step.\. It knows everything said up to there/,
  );
  // Its beginning is in the main line, and here are only its last words.
  await expect(messages(thread(page))).toHaveCount(0);
  // In plain text the marks around them have nothing to do.
  await expect(thread(page).locator(".begins")).toContainText("The token only");

  await ws.script([{ text: ["Back to the card"] }]);
  await send(thread(page), "And refunds?");
  await expect(messages(thread(page)).last()).toContainText("Back to the card");
  await branchFrom(messages(thread(page)).last());
  await expect(thread(page).locator("h2").first()).toHaveText("Thread 2");
  await ws.script([{ text: ["Thirty days"] }]);
  await send(thread(page), "For how long?");
  await expect(messages(thread(page)).last()).toContainText("Thirty days");

  const { items } = await ws.call("thread.list", { session_id: session });
  const [one, two] = items;
  expect(one).toMatchObject({ parent_thread_id: null, fork_message_id: first });
  expect(two).toMatchObject({ parent_thread_id: one?.id, depth: 2 });
  // The engine sends the whole way down to the agent, and nothing beside it.
  const sent = JSON.stringify((await ws.requests()).at(-1));
  for (const part of [SAID, "Back to the card", "For how long?"])
    expect(sent).toContain(part);
  expect(sent).not.toContain("Later it is");
  // What the second one begins with is not repeated in it, but can be seen.
  await expect(messages(thread(page))).toHaveCount(2);
  const begins = thread(page).locator(".begins");
  await expect(begins.locator(".begins-with:visible")).toHaveCount(1);
  await begins.locator("summary").click();
  await expect(begins.locator(".begins-with:visible")).toHaveText([
    /Payment step, up to .*Margo.*The token only/,
    /And refunds\?, up to .*Margo.*Back to the card/,
  ]);
});

test("rollup_tree: how many there are, how they hang together, and how each is", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const page = await open(ws, session);
  const said = await talk(ws, session, "Hello", "Hello");
  await expect(messages(main(page))).toHaveCount(2);
  const toThreads = page.locator(".session-header .to-threads");
  await expect(toThreads).toHaveCount(0);
  const refunds = await fork(ws, session, said, "Refunds");
  await expect(toThreads).toHaveText("1 thread");
  // The map is in the tab of a thread.
  await expect(tree(page)).toHaveCount(0);
  await sideBySide(ws, session, refunds.id);
  await expect(tree(page)).toBeVisible();
  await expect(page.getByRole("heading", { name: /thread/ })).toHaveText(
    "1 thread, 1 open",
  );
  const inside = await talk(ws, session, "How?", "Like this", refunds.id);
  await fork(ws, session, said, "Apple Pay");
  // Comes after the other, and is above it because of where it belongs.
  await fork(ws, session, inside, "How long?", refunds.id);
  await expect
    .poll(() => drawn(page))
    .toEqual([
      "1 Payment step, Main",
      "2 Refunds, Open",
      "3 How long?, Open",
      "2 Apple Pay, Open",
    ]);
  await ws.call("thread.park", { id: refunds.id });
  await expect.poll(() => drawn(page)).toContainEqual("2 Refunds, Parked");
  await expect(page.getByRole("heading", { name: /3 threads/ })).toHaveText(
    "3 threads, 2 open",
  );
  // Those below a parked one are not parked.
  expect(await drawn(page)).toContainEqual("3 How long?, Open");
  // And under the message where they begin, in the order they came.
  await expect(
    messages(main(page))
      .last()
      .getByRole("list", { name: /Threads/ }),
  ).toHaveText(/^Refunds.*Parked.*Apple Pay.*Open$/);

  await tree(page)
    .getByRole("treeitem", { name: /Refunds/ })
    .click();
  await expect(thread(page)).toContainText("This thread is parked");
  await expect(field(thread(page))).toHaveCount(0);
  await thread(page).getByRole("button", { name: "Pick it up" }).click();
  await expect(field(thread(page))).toBeFocused();
  await expect.poll(() => drawn(page)).toContainEqual("2 Refunds, Open");
  // The app shows both before the engine has done them.
  const status = async () =>
    (await ws.call("thread.get", { id: refunds.id })).status;
  await expect.poll(status).toBe("open");
  await thread(page).getByRole("button", { name: "Park it" }).click();
  await expect(thread(page)).toContainText("This thread is parked");
  await expect.poll(status).toBe("parked");

  // Titles go with everything said in the session, wherever they are shown.
  await ws.call("session.purge", { id: session });
  await expect(thread(page)).toHaveCount(0);
  await sideBySide(ws, session, refunds.id);
  await expect(tree(page)).not.toContainText("Refunds");
  await expect(tree(page)).toContainText("Deleted name");
  await expect(thread(page).locator("h2").first()).toHaveText("Deleted name");
  await expect(thread(page).locator(".begins")).not.toContainText("Hello");
});

test("thread_switch: each line keeps its draft and its place", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const long = (what: string) =>
    Array.from({ length: 50 }, (_, i) => `${what} ${i}`).join("\n\n");
  const said = await talk(ws, session, "Main", long("Main"));
  const a = await fork(ws, session, said, "First");
  const inA = await talk(ws, session, "First", long("First"), a.id);
  const b = await fork(ws, session, inA, "Second", a.id);
  await talk(ws, session, "Second", long("Second"), b.id);
  // The threads have their tabs beside the main line, which stays in view.
  await sideBySide(ws, session, a.id);
  const { page } = ws;

  const lines = [
    { at: [session, "main"], line: main(page), draft: "for the main line" },
    { at: [session, "thread", a.id], line: thread(page), draft: "for first" },
    { at: [session, "thread", b.id], line: thread(page), draft: "for second" },
  ];
  /** The first paragraph that can be seen, and where. */
  const seen = (line: Locator) =>
    line.locator(".log").evaluate((log) => {
      const edge = log.getBoundingClientRect().top;
      const first = [...log.querySelectorAll(".text p")].find(
        (p) => p.getBoundingClientRect().top > edge,
      );
      const top = first?.getBoundingClientRect().top ?? 0;
      return `${first?.textContent} at ${Math.round(top - edge)}`;
    });
  /** Where it is once scrolling has stopped. A slow machine is still on its way. */
  const settled = async (line: Locator) => {
    let last = "";
    await expect
      .poll(
        async () => {
          const now = await seen(line);
          const same = now === last;
          last = now;
          return same;
        },
        { intervals: [250] },
      )
      .toBe(true);
    return last;
  };
  const places: string[] = [];
  for (const { at, line, draft } of lines) {
    await open(ws, ...at);
    await field(line).fill(draft);
    await line.locator(".log").hover();
    await page.mouse.wheel(0, -700);
    await expect(
      line.getByRole("button", { name: "Go to the end" }),
    ).toBeVisible();
    places.push(await settled(line));
  }
  // The main line was there all along, beside the threads.
  expect(await seen(main(page))).toBe(places[0]);
  for (const [at, { at: address, line, draft }] of [
    ...lines.entries(),
    ...lines.toReversed().map((each, i) => [2 - i, each] as const),
  ]) {
    await open(ws, ...address);
    await expect(field(line)).toHaveValue(draft);
    await expect.poll(() => seen(line)).toBe(places[at]);
  }
  // Also where there is room for only one of them.
  await page.setViewportSize({ width: 700, height: 800 });
  const narrow: string[] = [];
  for (const { at, line } of lines) {
    await open(ws, ...at);
    narrow.push(await settled(line));
  }
  for (const [at, { at: address, line, draft }] of lines.entries()) {
    await open(ws, ...address);
    await expect(field(line)).toHaveValue(draft);
    await expect.poll(() => seen(line)).toBe(narrow[at]);
  }
});

test("threads_nested_offered: as deep as they go, and then it says why not", async ({
  ws,
}) => {
  test.slow();
  const { session } = await ws.talk();
  const { threadDepth } = CHAT_LIMITS;
  let said = await talk(ws, session, "Level 0", "Reply 0");
  let last: Thread | undefined;
  let above: Thread | undefined;
  for (let level = 1; level <= threadDepth; level++) {
    above = last;
    last = await fork(ws, session, said, `Thread at ${level}`, above?.id);
    said = await talk(ws, session, "Go on", `Reply ${level}`, last.id);
  }
  const page = await open(ws, session, "thread", above?.id as string);
  const button = thread(page).getByRole("button", { name: /Branch from/ });
  await messages(thread(page)).last().hover();
  await expect(button.last()).toBeVisible();
  await expect(thread(page)).not.toContainText("none can branch");

  // Where am I: the place on the map.
  const here = tree(page).locator("[aria-current]");
  await expect(here).toHaveText(/Thread at 15.*Level 15, Open/);
  await expect(here).toHaveAttribute("aria-level", "16");
  await expect(here).toBeInViewport();

  await tree(page).getByRole("treeitem", { name: "Thread at 16" }).click();
  await expect(thread(page)).toContainText(
    "It is 16 levels deep, which is as deep as threads go, so none can branch from here.",
  );
  await messages(thread(page)).last().hover();
  await expect(button).toHaveCount(0);
  // In a small window the map would leave no room for what is said, so there is
  // only the way up.
  await page.setViewportSize({ width: 500, height: 560 });
  await expect(tree(page)).toHaveCount(0);
  const path = page.getByRole("navigation", { name: /^Where .* is$/ });
  await expect(path).toContainText(
    /Payment step.*and 14 threads in between.*Thread at 15/,
  );
  await path.getByRole("link", { name: /Back to .*Thread at 15/ }).click();
  await expect(thread(page).locator("h2").first()).toHaveText("Thread at 15");
  await path.getByRole("link", { name: "Payment step" }).click();
  await expect(main(page)).toBeVisible();
  await expect(field(main(page))).toBeFocused();
  // And back to where one was, with the map for whoever wants it.
  await page.getByRole("link", { name: "16 threads" }).click();
  await expect(thread(page).locator("h2").first()).toHaveText("Thread at 15");
  await page.getByRole("button", { name: /^16 threads/ }).click();
  await expect(path).toHaveCount(0);
  await expect(here).toHaveText(/Thread at 15/);
  await expect(here).toBeInViewport();
});

test("what it begins with leads there, and follows what is deleted", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  // So much that the branch is far up, in a part that is not loaded.
  const said = await talk(ws, session, "The question", "Here it\u{202e} began");
  for (let i = 0; i < 40; i++) await talk(ws, session, `Q ${i}`, `A ${i}`);
  const { id } = await fork(ws, session, said, "<b>Bold</b> & co");
  const page = await open(ws, session, "thread", id);
  // Nothing that somebody wrote is markup, or hides.
  await expect(thread(page).locator("h2").first()).toHaveText(
    "<b>Bold</b> & co",
  );
  const begins = thread(page).locator(".begins-with");
  await expect(begins.locator(".hidden-character")).toHaveText("U+202E");
  const there = main(page).locator(`[data-message="${said}"]`);
  await expect(there).toHaveCount(0);
  await sideBySide(ws, session, id);
  await expect(there).toHaveCount(0);

  await begins.click();
  await expect(there).toBeFocused();
  await expect(there).toBeInViewport();
  // The thread is still open beside it.
  await expect(thread(page)).toBeVisible();
  await expect(page).toHaveURL(new RegExp(`/session/${session}$`));
  await expect(there.getByRole("link", { name: /Bold/ })).toBeVisible();

  // Where there is room for one, it goes to the other.
  await page.setViewportSize({ width: 600, height: 700 });
  await expect(thread(page)).toHaveCount(0);
  await open(ws, session, "thread", id);
  await expect(main(page)).toHaveCount(0);
  await begins.click();
  await expect(page).toHaveURL(new RegExp(`/session/${session}$`));
  await expect(there).toBeFocused();
  await expect(there).toBeInViewport();

  await page.setViewportSize({ width: 1440, height: 900 });
  await open(ws, session, "thread", id);
  await ws.call("message.purge", { id: said });
  await expect(begins).toContainText("was deleted for good");
  await expect(begins).not.toContainText("began");

  // Also in one that was looked at before, and not while that happened.
  const next = await talk(ws, session, "Another", "canary-in-a-beginning");
  const other = await fork(ws, session, next, "Other");
  await open(ws, session, "thread", other.id);
  await expect(begins).toContainText("canary-in-a-beginning");
  await open(ws, session, "thread", id);
  await expect(begins).not.toContainText("canary-in-a-beginning");
  await ws.call("message.purge", { id: next });
  await expect(main(page)).not.toContainText("canary-in-a-beginning");
  const pid = (await ws.goober.enginePid()) as number;
  process.kill(pid, "SIGSTOP");
  await open(ws, session, "thread", other.id);
  await expect(thread(page)).toContainText("It begins with everything");
  await expect(begins).toHaveCount(0);
  process.kill(pid, "SIGCONT");
  await expect(begins).toContainText("was deleted for good");
});

test("a thread tells who gets what was said before it", async ({ ws }) => {
  const { session } = await ws.talk();
  const said = await talk(ws, session, "Hello", "Hello");
  const { id } = await fork(ws, session, said, "Aside");
  const page = await open(ws, session, "thread", id);
  const notice = thread(page).locator('[data-bar="provider"]');
  await field(thread(page)).fill("And you?");
  await expect(notice).toHaveCount(0);
  await field(thread(page)).fill("@finch and you?");
  await expect(notice).toContainText(
    /Finch.* answers through Fireworks\. Everything said here so far goes there too/,
  );
});

test("a question in one thread is seen from everywhere", async ({ ws }) => {
  const { session } = await ws.talk();
  const said = await talk(ws, session, "Hello", "Hello");
  const asking = await fork(ws, session, said, "Costly");
  const other = await fork(ws, session, said, "Other");
  await sideBySide(ws, session, other.id);
  const { page } = ws;
  await ws.call("limits.set", { burst_ask: { micro_usd: 1 } });
  await ws.call("session.send_message", {
    session_id: session,
    thread_id: asking.id,
    text: "Go on",
  });
  const row = tree(page).getByRole("treeitem", { name: /Costly/ });
  await expect(row).toHaveText(/Asks you/);
  await expect(main(page).getByRole("link", { name: /Costly/ })).toHaveText(
    /Asks you/,
  );
  expect(await violations(page)).toEqual([]);
  // Also after the page was loaded again, and where the map is not seen.
  await page.reload();
  await expect(row).toHaveText(/Asks you/);
  await page.setViewportSize({ width: 600, height: 560 });
  const toMap = page.getByRole("button", { name: /2 threads.*Asks you/ });
  await expect(toMap).toHaveAttribute("aria-expanded", "false");
  await expect(row).toHaveCount(0);
  await open(ws, session, "main");
  await page.getByRole("link", { name: /2 threads.*Asks you/ }).click();
  await toMap.click();
  await row.click();
  await ws.call("limits.set", { burst_ask: "off" });
  await ws.script([{ text: ["Here"], open: true }]);
  await thread(page).getByRole("button", { name: "Continue" }).click();
  await expect(messages(thread(page)).last()).toContainText("Here");
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(row).toHaveText(/Writing/);
  // Parking it lets the reply come to its end.
  await thread(page).getByRole("button", { name: "Park it" }).click();
  await ws.more({ text: [" and there"] });
  await expect(messages(thread(page)).last()).toContainText("Here and there");
  await expect(row).toHaveText(/Parked/);
});

test("what waits in a thread goes on waiting while it is parked", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const said = await talk(ws, session, "Hello", "Hello");
  const { id } = await fork(ws, session, said, "Aside");
  const page = await open(ws, session, "thread", id);
  await ws.script([{ text: ["Busy"], open: true }]);
  await send(thread(page), "One");
  await expect(messages(thread(page)).last()).toContainText("Busy");
  await send(thread(page), "Two");
  await expect(thread(page).locator("[data-queued]")).toContainText("Two");
  await thread(page).getByRole("button", { name: "Park it" }).click();
  // The app shows it before the engine has done it, and "Two" would be sent.
  await expect
    .poll(async () => (await ws.call("thread.get", { id })).status)
    .toBe("parked");
  await ws.more({ text: ["."] });
  await expect(messages(thread(page)).last()).toHaveAttribute(
    "data-state",
    "complete",
  );
  await expect(thread(page).locator("[data-queued]")).toContainText("Two");
  await ws.script([{ text: ["Second"] }]);
  await thread(page).getByRole("button", { name: "Pick it up" }).click();
  const left = thread(page).locator('[data-bar="left-waiting"]');
  await expect(left).toContainText("or the thread was parked");
  await left.getByRole("button", { name: "Send now" }).click();
  await expect(messages(thread(page)).last()).toContainText("Second");
});

test("thread_error_sentences: why no thread was begun, and a name that can change", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const said = await talk(ws, session, "Hello", "Hello");
  const { id } = await fork(ws, session, said);
  await sideBySide(ws, session, id);
  const { page } = ws;
  const heading = thread(page).locator("h2").first();
  const rename = thread(page).getByRole("button", { name: "Rename" });
  const name = thread(page).getByLabel("What this thread is called");
  await expect(heading).toHaveText("Thread 1");
  await rename.click();
  await expect(name).toBeFocused();
  await name.fill("Refunds");
  await name.press("Enter");
  await expect(heading).toHaveText("Refunds");
  await expect(rename).toBeFocused();
  await expect.poll(() => drawn(page)).toContainEqual("2 Refunds, Open");
  await rename.click();
  await name.fill("Never mind");
  await name.press("Escape");
  await expect(heading).toHaveText("Refunds");
  await expect
    .poll(async () => (await ws.call("thread.get", { id })).title)
    .toEqual({ text: "Refunds" });
  // An empty one is none.
  await rename.click();
  await name.fill("");
  await name.press("Enter");
  await expect(heading).toHaveText("Thread 1");

  // Somebody else is faster: the engine says no, and the app says why.
  await expect(messages(main(page))).toHaveCount(2);
  const pid = (await ws.goober.enginePid()) as number;
  process.kill(pid, "SIGSTOP");
  const answers = messages(main(page)).last();
  await answers.hover();
  await answers.getByRole("button", { name: /Branch from/ }).click();
  process.kill(pid, "SIGKILL");
  await expect(page.locator(".toast")).toContainText(/connection/);
  await ws.goober.connected();
  await ws.call("session.close", { id: session });
  await expect(thread(page)).toContainText("The session is closed");
  await answers.hover();
  await expect(answers.getByRole("button", { name: /Branch/ })).toHaveCount(0);
});

test("threads_keyboard_a11y: all of it without a mouse, at every size", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  const said = await talk(ws, session, "Hello", "Hello");
  const refunds = await fork(ws, session, said, "Refunds");
  const inside = await talk(ws, session, "How?", "So", refunds.id);
  await fork(ws, session, inside, "How long?", refunds.id);
  await fork(ws, session, said, "Apple Pay");
  await sideBySide(ws, session, refunds.id);
  const { page } = ws;
  const row = (name: RegExp) => tree(page).getByRole("treeitem", { name });
  await expect(row(/Apple Pay/)).toBeVisible();

  // The map is one stop for Tab, and the arrows lead around in it.
  await row(/Payment step/).focus();
  for (const [key, name] of [
    ["ArrowDown", /Refunds/],
    ["ArrowRight", /How long/],
    ["ArrowRight", /How long/],
    ["ArrowLeft", /Refunds/],
    ["End", /Apple Pay/],
    ["Home", /Payment step/],
    ["ArrowUp", /Payment step/],
    ["ArrowDown", /Refunds/],
  ] as const) {
    await page.keyboard.press(key);
    await expect(row(name)).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await expect(field(thread(page))).toBeFocused();
  await expect(row(/Refunds/)).toHaveAttribute("aria-selected", "true");

  // From message to message, and off from one of them.
  await expect(messages(thread(page))).toHaveCount(2);
  await thread(page).locator(".log").focus();
  await page.keyboard.press("Enter");
  await expect(messages(thread(page)).last()).toBeFocused();
  // Past the one that copies, and the one that hands off.
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(
    messages(thread(page))
      .last()
      .getByRole("button", { name: /Branch/ }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(thread(page).locator("h2").first()).toHaveText("Thread 4");
  await expect(field(thread(page))).toBeFocused();
  await thread(page).getByRole("button", { name: "Park it" }).focus();
  await page.keyboard.press("Enter");
  const up = thread(page).getByRole("button", { name: "Pick it up" });
  await expect(up).toBeVisible();
  await up.focus();
  await page.keyboard.press("Enter");
  await expect(field(thread(page))).toBeFocused();

  for (const [width, height, scale] of [
    [1440, 900, 1],
    [1000, 700, 1],
    [480, 600, 1],
    [1440, 900, 2],
    [720, 900, 2],
  ] as const) {
    await page.setViewportSize({ width, height });
    await page.evaluate((scale) => {
      const { style } = document.documentElement;
      style.setProperty("--text-scale", String(scale));
    }, scale);
    for (const part of ["thread", "threads"]) {
      const id = part === "thread" ? [refunds.id] : [];
      await open(ws, session, part, ...id);
      const where = `${part} ${width} x${scale}`;
      expect(await violations(page), where).toEqual([]);
      const wide = await page.evaluate(() =>
        [
          ...document.querySelectorAll(
            ".screen, .threads, .thread-map, .thread-header, .thread .log, .thread .talk-end",
          ),
        ]
          .filter((each) => each.scrollWidth > each.clientWidth)
          .map((each) => `${each.className} ${each.scrollWidth}`),
      );
      expect(wide, where).toEqual([]);
    }
    await open(ws, session, "thread", refunds.id);
    // Something can be read, and the field is not squeezed away.
    const heights = await thread(page).evaluate((thread) =>
      [".log", "textarea"].map(
        (name) => thread.querySelector(name)?.clientHeight ?? 0,
      ),
    );
    expect(heights[0] ?? 0, `${width} x${scale}`).toBeGreaterThan(100);
    expect(heights[1] ?? 0, `${width} x${scale}`).toBeGreaterThan(15);
  }
  await page.evaluate(() =>
    document.documentElement.style.removeProperty("--text-scale"),
  );
  for (const width of [1440, 600]) {
    await page.setViewportSize({ width, height: 900 });
    await expectReachable(page);
  }
  // The way down goes when it was used, and the keyboard does not go with it.
  await ws.script([{ text: [`${"A line\n\n".repeat(60)}The end`] }]);
  await send(thread(page), "A lot");
  await ws.quiet(session, refunds.id);
  await expect(
    thread(page).getByText("The end", { exact: true }),
  ).toBeInViewport();
  await expect(
    thread(page).locator("[data-message] .message-cost").last(),
  ).toHaveCount(1);
  const log = thread(page).locator(".log");
  await log.focus();
  // It scrolls there over several frames. A move of the app that is not drawn
  // yet can take the place of the first one.
  await expect(async () => {
    await page.keyboard.press("Home");
    const top = () => log.evaluate((it) => it.scrollTop);
    await expect.poll(top, { timeout: 5_000 }).toBe(0);
  }).toPass();
  const down = thread(page).getByRole("button", { name: "Go to the end" });
  await down.focus();
  await page.keyboard.press("Enter");
  await expect(down).toHaveCount(0);
  await expect(log).toBeFocused();
  // The tour points at the way to begin a thread.
  await open(ws, session);
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(page.locator('[data-tour-part="thread-branch"]')).toHaveText(
    "Start a thread",
  );
  await page.locator('[data-tour-part="thread-branch"]').click();
  await expect(thread(page).locator("h2").first()).toHaveText("Thread 5");
  // Whoever wants nothing to move sees nothing move.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await tree(page).getByRole("treeitem").first().hover();
  await page.mouse.click(1, 1);
  expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
});
