// A session as one place: its conversation and its threads are tabs beside its
// terminals and coding runs. What has an address, what Back does, what stays when
// nobody looks at it, and who has the keyboard. How tabs are arranged is in
// workarea.spec.ts, and what is said in a thread is in threads.spec.ts.

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import type { LayoutTab } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import {
  anId,
  Desk,
  paneOf,
  sideBySide,
  splitOf,
  tabOf,
  tabsIn,
} from "./desk.ts";
import { quietShell, screenOf } from "./terminals.ts";
import { installTool, startRun, TOOL } from "./tools.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const SESSION = "Payment step, Session";
/** No other text has it, so whatever has it was written by the user. */
const CANARY = "canary-draft-7c21";

interface Talk {
  desk: Desk;
  session: string;
  project: string;
  margo: string;
}

/** A session in which an agent has answered once. It is on display. */
async function talkIn(ws: Workspace): Promise<Talk> {
  await quietShell(ws.goober);
  await installTool(ws);
  const { session, project, margo } = await ws.answered();
  const desk = new Desk(ws, project, session);
  await desk.show();
  await desk.shows(`[${SESSION}]`);
  return { desk, session, project, margo };
}

/** A thread at the last message, made by another client. */
async function fork(
  ws: Workspace,
  session_id: string,
  title: string,
): Promise<string> {
  const { messages } = await ws.quiet(session_id);
  const at_message_id = messages.at(-1)?.id as string;
  const made = { session_id, at_message_id, title };
  return (await ws.call("thread.fork", made)).id;
}

/** So many messages, and the last one is an answer. */
async function say(
  ws: Workspace,
  session_id: string,
  times: number,
  word: string,
): Promise<void> {
  for (let at = 1; at <= times; at++) {
    await ws.script([{ text: [`${word} answer ${at}`] }]);
    await ws.call("session.send_message", {
      session_id,
      text: `${word} ${at}`,
    });
    await ws.quiet(session_id);
  }
}

const field = (page: Page) =>
  page.locator(".work-panel:not([hidden]) .composer textarea");
const fieldOf = (page: Page, line: "main" | "thread") =>
  page.locator(
    `${line === "main" ? ".session-body > .talk" : ".thread"} .composer textarea`,
  );
const crumbs = (page: Page) =>
  page.getByRole("navigation", { name: "Where you are" });
const map = (page: Page) => page.getByRole("tree");
const row = (page: Page, name: string) =>
  map(page).getByRole("treeitem", { name });
const toThreads = (page: Page) => page.locator(".to-threads a");
const ofSession = (page: Page, name: string) =>
  page.locator(".tree-session", { hasText: name });

const hash = (page: Page) => page.evaluate(() => location.hash);
const steps = (page: Page) =>
  page.evaluate(() => [
    navigation.entries().length,
    navigation.currentEntry?.index,
  ]);
const back = (page: Page) => page.evaluate(() => history.back());
const forward = (page: Page) => page.evaluate(() => history.forward());

/** As a link from somewhere else, such as a search or a notification. */
async function follow(desk: Desk, ...parts: string[]): Promise<void> {
  await desk.page.evaluate(
    (hash) => {
      location.hash = hash;
    },
    `#/projects/session/${[desk.session, ...parts].join("/")}`,
  );
}

const refOf = async (desk: Desk, kind: LayoutTab["kind"]): Promise<string> =>
  tabsIn((await desk.settled()).layout).find((tab) => tab.kind === kind)
    ?.ref as string;

/** Where a text is on the disk, among what the app and the engine keep. */
async function filesWith(dir: string, text: string): Promise<string[]> {
  const all = await readdir(dir, { recursive: true, withFileTypes: true });
  const found: string[] = [];
  for (const entry of all) {
    if (!entry.isFile()) continue;
    const path = join(entry.parentPath, entry.name);
    // What a program has open can be gone in the next moment.
    const bytes = await readFile(path).catch(() => Buffer.from(""));
    const isThere = [Buffer.from(text), Buffer.from(text, "utf16le")].some(
      (it) => bytes.includes(it),
    );
    if (isThere) found.push(path);
  }
  return found;
}

// Addresses -----------------------------------------------------------------------

test("workspace_address_and_links: each address leads to its tab, and adds nothing else", async ({
  ws,
}) => {
  const { desk, session, project } = await talkIn(ws);
  const { page } = desk;
  const refunds = await fork(ws, session, "Refunds");
  await desk.terminalBy("Meta+d");
  const terminal = await refOf(desk, "terminal");
  const left = `[${SESSION}] | [Terminal 1]`;
  await desk.shows(left);
  expect(await hash(page)).toBe(
    `#/projects/session/${session}/terminal/${terminal}`,
  );

  // From somewhere else, and it is as it was left.
  await ws.open("projects");
  await follow(desk);
  await desk.shows(left);

  await ws.open("projects");
  await follow(desk, "thread", refunds);
  await desk.shows(`[${SESSION}] | Terminal 1 [Refunds, Thread]`);
  await expect(fieldOf(page, "thread")).toBeFocused();
  await follow(desk, "terminal", terminal);
  const three = `[${SESSION}] | [Terminal 1] Refunds, Thread`;
  await desk.shows(three);
  await expect(desk.inUse).toHaveCount(1);

  // What nothing here can show yet leaves it as it is.
  const before = await desk.settled();
  for (const address of [
    ["plan", session],
    ["file", anId()],
    ["other", "x"],
  ]) {
    await ws.open("projects");
    await follow(desk, ...address);
    await desk.shows(three);
  }
  expect(await desk.settled()).toEqual(before);

  const run = await startRun(ws, project);
  await run.works();
  await follow(desk, "run", run.id);
  await desk.shows(
    `[${SESSION}] | Terminal 1 Refunds, Thread [${TOOL}, Coding agent, at work]`,
  );
  await follow(desk, "main");
  await expect(fieldOf(page, "main")).toBeFocused();
  // All that was there is there, where it was, and one more.
  const after = tabsIn((await desk.settled()).layout);
  expect(after.filter(({ ref }) => ref !== run.id)).toEqual(
    tabsIn(before.layout),
  );

  // It is in another session, so that one comes, with everything it has.
  const other = await desk.another("Receipts");
  await other.show();
  await other.shows("[Receipts, Session]");
  await follow(other, "terminal", terminal);
  await desk.shows(
    `[${SESSION}] | [Terminal 1] Refunds, Thread ${TOOL}, Coding agent, at work`,
  );
  await follow(other, "thread", refunds);
  await desk.shows(
    `[${SESSION}] | Terminal 1 [Refunds, Thread] ${TOOL}, Coding agent, at work`,
  );
  expect(tabsIn((await other.stored()).layout)).toHaveLength(1);
});

test("workspace_address_and_links: what is gone says so, and opens nothing", async ({
  ws,
}) => {
  const { desk } = await talkIn(ws);
  const { page } = desk;
  const before = await desk.settled();
  for (const [part, words] of [
    ["thread", "This thread isn't here."],
    ["terminal", "This terminal isn't there any more."],
    ["run", "This coding agent isn't there any more."],
  ] as const) {
    await ws.open("projects");
    await follow(desk, part, anId());
    await expect(desk.toast.last()).toContainText(words);
    await desk.shows(`[${SESSION}]`);
    expect(await hash(page)).toBe(`#/projects/session/${desk.session}`);
  }
  await ws.open("projects");
  await follow(desk, "threads");
  await expect(desk.toast.last()).toContainText(
    "This session has no threads yet.",
  );
  expect(await desk.settled()).toEqual(before);

  await ws.open("projects", "session", anId());
  await expect(page.locator("main h1")).toHaveText("This session isn't here");
  await expect(desk.tabs).toHaveCount(0);

  // One that is closed can be read, and nothing is sent in it.
  await ws.call("session.close", { id: desk.session });
  await desk.show();
  await expect(page.getByText("Hm?", { exact: true })).toBeVisible();
  await expect(field(page)).toHaveCount(0);
});

test("back_forward_tabs: Back goes to what was shown, and opens and moves nothing", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const refunds = await fork(ws, session, "Refunds");
  await desk.terminalBy("Meta+t");
  await desk.terminalBy("Meta+t");
  await follow(desk, "thread", refunds);
  const all = (front: string) =>
    [SESSION, "Terminal 1", "Terminal 2", "Refunds, Thread"]
      .map((name) => (name === front ? `[${name}]` : name))
      .join(" ");
  await desk.shows(all("Refunds, Thread"));

  await desk.tab("Terminal 1").click();
  await desk.tab(SESSION).click();
  await desk.tab("Terminal 2").click();
  await desk.shows(all("Terminal 2"));
  const stored = tabsIn((await desk.settled()).layout);
  await back(page);
  await desk.shows(all(SESSION));
  await expect(fieldOf(page, "main")).toBeFocused();
  await back(page);
  await desk.shows(all("Terminal 1"));
  await expect(desk.inUse).toHaveCount(1);
  await forward(page);
  await forward(page);
  await desk.shows(all("Terminal 2"));
  expect(tabsIn((await desk.settled()).layout)).toEqual(stored);

  // Arranging is no step, and neither is what somebody else does.
  const before = await steps(page);
  await desk.moveTo("To the right of this pane");
  await desk.shows(`${SESSION} Terminal 1 [Refunds, Thread] | [Terminal 2]`);
  const line = page.locator(".work-divider");
  await line.focus();
  await desk.press("ArrowLeft", "ArrowLeft");
  await fork(ws, session, "Apple Pay");
  expect(await steps(page)).toEqual(before);
  await expect.poll(() => hash(page)).toMatch(/\/terminal\//);

  // Another session is one, with its tab.
  const other = await desk.another("Receipts");
  await ofSession(page, "Receipts").click();
  await other.shows("[Receipts, Session]");
  await back(page);
  await desk.shows(`${SESSION} Terminal 1 [Refunds, Thread] | [Terminal 2]`);
  await expect(ofSession(page, "Payment step")).toHaveAttribute(
    "aria-current",
    "page",
  );
});

test("back_forward_tabs: a tab that is closed is left out, and the menu has both ways", async ({
  ws,
}) => {
  const { desk } = await talkIn(ws);
  await desk.terminalBy("Meta+t");
  await desk.terminalBy("Meta+t");
  await desk.tab("Terminal 1").click();
  await desk.tab(SESSION).click();
  await desk.tab("Terminal 1").click();
  await desk.type("exit");
  await desk.shows(`${SESSION} [Terminal 1, ended] Terminal 2`);
  await desk.tab("Terminal 2").click();
  await desk.tab("Terminal 1").click();
  await desk.press("Meta+w");
  await expect(desk.tabs).toHaveCount(2);
  await desk.tab("Terminal 2").click();
  await expect(desk.inUse).toHaveCount(1);

  const choose = (id: string) =>
    ws.goober.app.evaluate(({ Menu }, id) => {
      const item = Menu.getApplicationMenu()?.getMenuItemById(id);
      item?.click();
      return item?.accelerator;
    }, id);
  // Between them the user was in the one that is closed, more than once.
  expect(await choose("back")).toBe("Command+[");
  await desk.shows(`[${SESSION}] Terminal 2`);
  await expect(desk.tabs).toHaveCount(2);
  expect(await choose("forward")).toBe("Command+]");
  await desk.shows(`${SESSION} [Terminal 2]`);
  expect(tabsIn((await desk.settled()).layout)).toHaveLength(2);
});

// Who has the keyboard --------------------------------------------------------------

test("no_focus_theft: whoever types goes on typing, whatever happens around them", async ({
  ws,
}) => {
  const { desk, session, project } = await talkIn(ws);
  const { page } = desk;
  await desk.terminalBy("Meta+d");
  const run = await startRun(ws, project);
  await desk.takeAll();
  await run.works();
  await desk.tab("Terminal 1").click();
  await desk.type("cat");
  const before = await steps(page);
  const letters = "the quick brown fox jumps over the lazy dog".split("");
  const typed = letters.join("");
  const type = async (count: number) => {
    for (const letter of letters.splice(0, count))
      await page.keyboard.type(letter);
  };
  await type(6);
  // A reply arrives where the main line is on display, and grows.
  await ws.script([{ text: ["Here it comes"] }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: "Meanwhile",
  });
  await type(8);
  await expect(page.locator(".session-body")).toContainText("Here it comes");
  // A thread branches off, and something is said in it.
  const thread_id = await fork(ws, session, "Refunds");
  await expect(page.locator(".branches")).toContainText("Refunds");
  await type(8);
  await ws.script([{ text: ["Thirty days"] }]);
  await ws.call("session.send_message", {
    session_id: session,
    thread_id,
    text: "How long?",
  });
  await ws.quiet(session, thread_id);
  await type(8);
  // A run waits for the user, right behind the terminal that they type in.
  await run.asks();
  await desk.shows(
    `[${SESSION}] | [Terminal 1] ${TOOL}, Coding agent, waiting for you`,
  );
  await type(letters.length);
  await page.keyboard.press("Enter");
  await desk.reads(new RegExp(`^${typed}\n${typed}$`, "m"));
  await expect(desk.inUse).toHaveCount(1);
  expect(await steps(page)).toEqual(before);
  await expect(fieldOf(page, "main")).toHaveValue("");

  // The user goes to the same things, and is taken there.
  await desk.tab(TOOL).click();
  await expect(desk.terminal(TOOL).locator("textarea")).toBeFocused();
  await page.locator(".branches").getByText("Refunds").click();
  await expect(fieldOf(page, "thread")).toBeFocused();
});

test("no_focus_theft: a link that takes long opens nothing over what is typed meanwhile", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const refunds = await fork(ws, session, "Refunds");
  const { session: receipts } = await desk.another("Receipts");
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", {
    session_id: receipts,
    text: "Mail?",
  });
  const there = await fork(ws, receipts, "By mail");
  await desk.terminalBy("Meta+d");
  const engine = (await ws.goober.enginePid()) as number;
  // To a thread here, and to one that is in another session.
  for (const [at, thread] of [refunds, there].entries()) {
    await desk.tab("Terminal 1").click();
    await expect(desk.terminal("Terminal 1").locator("textarea")).toBeFocused();
    process.kill(engine, "SIGSTOP");
    try {
      await follow(desk, "thread", thread);
      await fieldOf(page, "main").click();
      await page.keyboard.type(`${at} still `);
    } finally {
      process.kill(engine, "SIGCONT");
    }
    // The engine has answered everything that came before this.
    await page.evaluate(() => window.goober.invoke("limits.get"));
    await page.keyboard.type("here ");
    await desk.shows(`[${SESSION}] | [Terminal 1]`);
    await expect(fieldOf(page, "main")).toBeFocused();
    expect(await hash(page)).toBe(`#/projects/session/${session}`);
  }
  await expect(fieldOf(page, "main")).toHaveValue("0 still here 1 still here ");
  // Whoever waits for it is taken there.
  await desk.tab("Terminal 1").click();
  await follow(desk, "thread", refunds);
  await expect(fieldOf(page, "thread")).toBeFocused();
});

test("top_bar_focused_only: the bar is about the tab in use, and each can be read without it", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const refunds = await fork(ws, session, "Refunds");
  await desk.arrange(
    splitOf(
      "row",
      paneOf(tabOf("session", session)),
      paneOf(tabOf("thread", refunds)),
    ),
  );
  await desk.shows(`[${SESSION}] | [Refunds, Thread]`);
  await desk.tab(SESSION).click();
  await expect(crumbs(page)).toContainText("Payment step");
  await expect(crumbs(page)).not.toContainText("Refunds");
  await fieldOf(page, "thread").click();
  await expect(crumbs(page)).toContainText("Refunds");
  await expect(page.locator(".trail")).toHaveCount(1);
  await fieldOf(page, "main").click();
  await expect(crumbs(page)).not.toContainText("Refunds");
  // Each says by itself what it is and who is in it.
  for (const header of [".session-header", ".thread-header"])
    await expect(page.locator(header)).toContainText("Margo");
  await expect(page.locator(".thread-header h2")).toContainText("Refunds");
});

// What stays when nobody looks ---------------------------------------------------------

test("hidden_tab_keeps_state: a draft and a place are there again, and never on disk", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  await toSize(ws, 1024, 700);
  await say(ws, session, 25, "First");
  const refunds = await fork(ws, session, "Refunds");
  await follow(desk, "thread", refunds);
  await field(page).fill(`${CANARY} thread`);
  await desk.tab(SESSION).click();
  await field(page).fill(`${CANARY} main`);

  // Forty messages up.
  const log = page.locator(".work-panel:not([hidden]) .log");
  const read = page.getByText("First 5", { exact: true });
  await expect(async () => {
    await log.evaluate((it) => it.scrollBy(0, -400));
    await expect(read).toBeInViewport({ timeout: 200 });
  }).toPass();
  const at = () => read.evaluate((it) => it.getBoundingClientRect().top);
  // It is still where the last turn of the wheel has left it.
  let top = Number.NaN;
  await expect
    .poll(async () => {
      const before = top;
      top = await at();
      return top === before;
    })
    .toBe(true);

  // Through more sessions than the app remembers what was said in.
  for (let count = 1; count <= 14; count++) {
    const other = await desk.another(`Other ${count}`);
    await other.show();
    await other.shows(`[Other ${count}, Session]`);
    // Only what is on display is on the page.
    await expect(page.locator(".session-body")).toHaveCount(1);
    await expect(page.locator("[data-message]")).toHaveCount(0);
    await expect(field(page)).toHaveValue("");
  }
  await desk.show();
  await desk.shows(`[${SESSION}] Refunds, Thread`);
  await expect(read).toBeInViewport();
  await expect.poll(async () => Math.abs((await at()) - top)).toBeLessThan(2);
  await expect(field(page)).toHaveValue(`${CANARY} main`);
  await desk.tab("Refunds").click();
  await expect(field(page)).toHaveValue(`${CANARY} thread`);

  // The same after the tab has gone to another pane, and in a new page.
  await desk.moveTo("To the right of this pane");
  await expect(fieldOf(page, "thread")).toHaveValue(`${CANARY} thread`);
  await page.reload();
  await desk.shows(`[${SESSION}] | [Refunds, Thread]`);
  await expect(fieldOf(page, "thread")).toHaveValue(`${CANARY} thread`);
  await expect(fieldOf(page, "main")).toHaveValue(`${CANARY} main`);

  expect(await filesWith(ws.goober.dir, CANARY)).toEqual([]);
  // What was sent is there, so it would have been found.
  expect(await filesWith(ws.goober.dir, "First 5")).not.toEqual([]);
  await ws.goober.close();
  expect(await filesWith(ws.goober.dir, CANARY)).toEqual([]);
});

test("hidden_tab_keeps_state: of thirty threads only the one in front is on the page", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const threads: string[] = [];
  for (let at = 1; at <= 30; at++)
    threads.push(await fork(ws, session, `Topic ${at}`));
  await desk.arrange(
    paneOf(
      tabOf("session", session),
      ...threads.map((id) => tabOf("thread", id)),
    ),
  );
  await expect(desk.tabs.first()).toHaveAttribute("aria-selected", "true");
  await expect
    .poll(async () => tabsIn((await desk.stored()).layout).length)
    .toBe(31);
  for (const at of [1, 30, 12]) {
    await follow(desk, "thread", threads[at - 1] as string);
    await expect(page.locator(".thread-header h2")).toHaveText(`Topic ${at}`);
    await expect(page.locator(".thread, .session-body")).toHaveCount(1);
    await expect(page.locator(".log")).toHaveCount(1);
  }
});

// Threads beside their session ------------------------------------------------------------

test("thread_beside_session: with the map above it, and behind the session where it is narrow", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  await fork(ws, session, "Refunds");
  const branch = page.locator(".branches").getByText("Refunds");
  await expect(branch).toBeVisible();
  await desk.shows(`[${SESSION}]`);
  await expect(map(page)).toHaveCount(0);
  await branch.click();
  await desk.shows(`[${SESSION}] | [Refunds, Thread]`);
  await expect(fieldOf(page, "thread")).toBeFocused();
  await expect(page.locator(".threads").getByRole("tree")).toHaveCount(1);
  await expect(page.locator(".session-body").getByRole("tree")).toHaveCount(0);
  await expect(map(page)).toHaveCount(1);

  // The same click where only one pane has room.
  const other = await desk.another("Receipts");
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", {
    session_id: other.session,
    text: "Hm?",
  });
  await fork(ws, other.session, "Scanning");
  await toSize(ws, 760, 640);
  await other.show();
  await page.locator(".branches").getByText("Scanning").click();
  await other.shows("Receipts, Session [Scanning, Thread]");
  await toSize(ws, 1440, 900);
  await other.shows("[Receipts, Session] | [Scanning, Thread]");
});

test("thread_tab_one_thread: a tab goes from one to another, and two can stand side by side", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const a = await fork(ws, session, "Refunds");
  const b = await fork(ws, session, "Apple Pay");
  await fork(ws, session, "Receipts");
  await follow(desk, "thread", a);
  await desk.shows(`${SESSION} [Refunds, Thread]`);
  await field(page).fill("Not sent yet");
  const tab = tabsIn((await desk.settled()).layout)[1]?.id;

  await row(page, "Apple Pay").click();
  await desk.shows(`${SESSION} [Apple Pay, Thread]`);
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("");
  await expect
    .poll(async () => tabsIn((await desk.settled()).layout)[1])
    .toMatchObject({ id: tab, ref: b });
  await back(page);
  await desk.shows(`${SESSION} [Refunds, Thread]`);
  await expect(field(page)).toHaveValue("Not sent yet");

  // In a tab of its own, and both have the map.
  await row(page, "Apple Pay").click({ modifiers: ["Meta"] });
  await desk.shows(`${SESSION} [Refunds, Thread] | [Apple Pay, Thread]`);
  await expect(map(page)).toHaveCount(2);
  const rowIn = (thread: string, name: string) =>
    page
      .getByRole("tabpanel", { name: thread })
      .getByRole("treeitem", { name });
  // It has a tab, so that one comes, and this one shows what it showed.
  await rowIn("Refunds", "Apple Pay").click();
  await desk.shows(`${SESSION} [Refunds, Thread] | [Apple Pay, Thread]`);
  await expect(
    page.getByRole("tabpanel", { name: "Apple Pay" }).locator("textarea"),
  ).toBeFocused();
  await rowIn("Apple Pay", "Payment step").click();
  await desk.shows(`[${SESSION}] Refunds, Thread | [Apple Pay, Thread]`);
  await expect(fieldOf(page, "main")).toBeFocused();

  await rowIn("Apple Pay", "Receipts").click({ button: "right" });
  await desk.menu
    .getByRole("menuitem", { name: "Open in its own tab" })
    .click();
  await desk.shows(
    `[${SESSION}] Refunds, Thread | [Apple Pay, Thread] | [Receipts, Thread]`,
  );
});

/** Where the lines and stops of the map are, on the screen. */
const drawing = (page: Page) =>
  page.evaluate(() => {
    const partOf = (element: Element, pseudo: string) => {
      const box = element.getBoundingClientRect();
      const style = getComputedStyle(element, pseudo);
      if (style.content === "none") return undefined;
      const px = (value: string) => Number.parseFloat(value);
      return {
        top: box.top + px(style.top),
        bottom: box.bottom - px(style.bottom),
        left: box.left + px(style.left),
        fill: style.backgroundColor,
      };
    };
    const lines = [...document.querySelectorAll(".map-line")];
    const at = lines.findIndex((it) => it.querySelector("[aria-current]"));
    const title = document.querySelector(".thread-title") as Element;
    return {
      at,
      joined: lines.map((it) => partOf(it, "::before")),
      stops: lines.map((it) =>
        partOf(it.querySelector(".map-dot") as Element, "::before"),
      ),
      names: lines.map(
        (it) => it.querySelector(".name")?.getBoundingClientRect().left ?? 0,
      ),
      toTitle: partOf(title, "::before"),
      dot: partOf(title, "::after"),
      map: document.querySelector(".thread-map")?.getBoundingClientRect()
        .bottom,
    };
  });

test("thread_line_station: the line of what is shown goes on below, the others end in a stop", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  await fork(ws, session, "Refunds");
  const pay = await fork(ws, session, "Apple Pay");
  await fork(ws, session, "Receipts");
  await follow(desk, "thread", pay);
  await expect(page.locator(".thread-title")).toContainText("Apple Pay");
  await expect(page.locator(".map-line")).toHaveCount(4);
  const { at, joined, stops, names, toTitle, dot, map } = await drawing(page);
  expect(at).toBe(2);
  // From its row on, without a gap, to the stop beside the title below.
  expect(joined.map((it) => it !== undefined)).toEqual([
    false,
    false,
    true,
    true,
  ]);
  const last = joined[3];
  if (!last || !toTitle || !dot || !map) throw new Error("no line is drawn");
  expect(Math.abs(last.top - (joined[2]?.bottom ?? 0))).toBeLessThan(1.5);
  expect(Math.abs(map - last.bottom)).toBeLessThan(2.5);
  expect(toTitle.top).toBeLessThan(map + 1.5);
  expect(toTitle.bottom).toBeGreaterThan(dot.top);
  expect(Math.abs(toTitle.left - last.left)).toBeLessThan(1);
  // Every thread has its stop before its name, and only one of them is full.
  for (const [at, stop] of stops.entries())
    expect(stop?.left).toBeLessThan(names[at] as number);
  const empty = "rgba(0, 0, 0, 0)";
  expect(stops.map((it) => it?.fill === empty)).toEqual([
    true,
    true,
    false,
    true,
  ]);
});

test("threads_entry_in_header: how many there are, and the way to the last one", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  await expect(page.locator(".session-header")).toContainText("Margo");
  await expect(toThreads(page)).toHaveCount(0);
  await fork(ws, session, "Refunds");
  const newest = await fork(ws, session, "Apple Pay");
  await expect(toThreads(page)).toHaveAccessibleName(/^2 threads/);

  // Nobody has seen one, so it is the newest.
  await toThreads(page).click();
  await desk.shows(`[${SESSION}] | [Apple Pay, Thread]`);
  await row(page, "Refunds").click();
  await desk.shows(`[${SESSION}] | [Refunds, Thread]`);
  await desk.press("Meta+w");
  await desk.shows(`[${SESSION}]`);
  await toThreads(page).click();
  await desk.shows(`[${SESSION}] | [Refunds, Thread]`);
  // It is open, so nothing else comes of another click.
  await desk.tab(SESSION).click();
  await toThreads(page).click();
  await desk.shows(`[${SESSION}] | [Refunds, Thread]`);
  await expect(fieldOf(page, "thread")).toBeFocused();
  await ws.call("thread.park", { id: newest });
  await expect(toThreads(page)).toHaveAccessibleName(/^2 threads/);
  await desk.press("Meta+w");

  // All of it is in one row, at every width.
  const header = page.locator(".session-header");
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
    [500, 700],
  ] as const) {
    await toSize(ws, width, height);
    await desk.shows(`[${SESSION}]`);
    const [box, most] = await header.evaluate((it) => [
      it.getBoundingClientRect().height,
      Math.max(
        ...[...it.querySelectorAll("button, a")].map(
          (each) => each.getBoundingClientRect().height,
        ),
      ),
    ]);
    expect(box).toBeLessThan(1.8 * (most as number));
    expect(
      await header.evaluate((it) => it.scrollWidth - it.clientWidth),
    ).toBeLessThanOrEqual(0);
  }
});

test("threads_entry_in_header: two side by side in a small window keep to one row each", async ({
  ws,
}) => {
  const { session } = await ws.answered();
  const { page } = ws;
  const refunds = await fork(ws, session, "Refunds");
  await sideBySide(ws, session, refunds);
  await toSize(ws, 1024, 700);
  await ws.open("projects", "session", session);
  const boxes = (within: string, parts: string) =>
    page.locator(within).evaluate(
      (it, parts) =>
        [...it.querySelectorAll(parts)].map((each) => {
          const { top, bottom } = each.getBoundingClientRect();
          return { top, bottom, middle: (top + bottom) / 2 };
        }),
      parts,
    );
  const inOneRow = async (within: string, parts: string, least: number) => {
    await expect(async () => {
      const all = (await boxes(within, parts)).map(({ middle }) => middle);
      expect(all.length).toBeGreaterThanOrEqual(least);
      expect(Math.max(...all) - Math.min(...all)).toBeLessThan(6);
    }).toPass();
  };
  const [main, thread] = [".session .composer-row", ".thread .composer-row"];
  // Two agents, one more, the threads, and the settings.
  await inOneRow(".session-header", "button, a", 5);
  await inOneRow(main, ":scope > button, .composer-end > *", 4);
  await inOneRow(thread, ":scope > button, .composer-end > *", 3);
  await inOneRow(".thread-header", "h2, .context-chip", 3);
  await expect(toThreads(page)).toBeVisible();
  // The words are gone from the page, and not for a screen reader.
  for (const name of ["Add agent", "Start a thread", /^Margo/])
    await expect(
      page.locator(".session").getByRole("button", { name }),
    ).toHaveCount(1);

  // The map is one row here, and two whole ones once somebody opens it.
  await expect(row(page, "Refunds")).toHaveCount(0);
  await page.getByRole("button", { name: /^1 thread/ }).click();
  const [map] = await boxes(".threads", ".thread-map");
  const [current] = await boxes(".threads", ".map-row[aria-current]");
  if (!map || !current) throw new Error("there is no map");
  expect(current.top).toBeGreaterThan(map.top);
  expect(current.bottom).toBeLessThanOrEqual(map.bottom);
});

test("address_threads_same: the address of the threads does what the button does", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  await fork(ws, session, "Refunds");
  await fork(ws, session, "Apple Pay");
  await desk.terminalBy("Meta+t");
  await desk.tab(SESSION).click();
  await toThreads(page).click();
  const shown = `[${SESSION}] Terminal 1 | [Apple Pay, Thread]`;
  await desk.shows(shown);
  const address = await hash(page);
  await desk.press("Meta+w");
  await desk.shows(`[${SESSION}] Terminal 1`);
  // What comes next looks as it did before, so this has to be stored by then.
  await desk.settled();

  await ws.open("projects");
  await follow(desk, "threads");
  await desk.shows(shown);
  await expect.poll(() => hash(page)).toBe(address);
  const before = await desk.settled();
  await ws.open("projects");
  await follow(desk, "threads");
  await desk.shows(shown);
  expect(await desk.settled()).toEqual(before);
});

test("begun_thread_tab_stored: a thread that has just begun has a tab, also after a restart", async ({
  ws,
}) => {
  const { desk } = await talkIn(ws);
  const { page } = desk;
  await page
    .locator(".session-body")
    .getByRole("button", { name: "Start a thread" })
    .click();
  // Its name says what it is, as that of a terminal does.
  const shown = `[${SESSION}] | [Thread 1]`;
  await desk.shows(shown);
  await expect
    .poll(async () => tabsIn((await desk.settled()).layout).length)
    .toBe(2);
  const before = await desk.settled();
  await fieldOf(page, "thread").fill(CANARY);
  await page.reload();
  await desk.shows(shown);
  await expect(fieldOf(page, "thread")).toHaveValue(CANARY);

  // It asks before what was written is out of sight.
  await desk.tab("Thread 1").focus();
  await desk.press("Meta+w");
  await expect(desk.dialog).toContainText(
    "You have written something here that isn't sent.",
  );
  await desk.dialog.getByRole("button", { name: "Cancel" }).click();
  await desk.shows(shown);
  expect(await filesWith(ws.goober.dir, CANARY)).toEqual([]);

  await ws.restart();
  await desk.show();
  await desk.shows(shown);
  expect((await desk.settled()).layout).toEqual(before.layout);
  await expect(fieldOf(desk.page, "thread")).toHaveValue("");
  expect(await filesWith(ws.goober.dir, CANARY)).toEqual([]);
});

test("close_rules_safe: closing a thread ends nothing, and what is being said goes on", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const thread_id = await fork(ws, session, "Refunds");
  await follow(desk, "thread", thread_id);
  await desk.shows(`${SESSION} [Refunds, Thread]`);
  await ws.script([{ text: ["Thirty"], open: true }]);
  await field(page).fill("How long?");
  await field(page).press("Enter");
  await expect(page.locator(".thread")).toContainText("Thirty");
  await desk.shows(`${SESSION} [Refunds, Thread, at work]`);
  await page.locator(".tab-close").click();
  await desk.shows(`[${SESSION}]`);
  await expect(desk.dialog).toHaveCount(0);
  await expect(page.locator(".tab-close")).toHaveCount(0);
  expect(
    (await ws.call("message.list", { session_id: session, thread_id })).burst
      ?.state,
  ).toBe("running");
  await ws.more({ text: [" days"] });
  const { messages } = await ws.quiet(session, thread_id);
  expect(messages.at(-1)?.body).toEqual({ text: "Thirty days" });
  expect(await ws.call("thread.get", { id: thread_id })).toMatchObject({
    status: "open",
  });

  // With something that isn't sent it asks, and keeps it all the same.
  await page.locator(".branches").getByText("Refunds").click();
  await fieldOf(page, "thread").fill("And then?");
  await page.locator(".tab-close").click();
  await desk.dialog.getByRole("button", { name: "Close the tab" }).click();
  await desk.shows(`[${SESSION}]`);
  await page.locator(".branches").getByText("Refunds").click();
  await expect(fieldOf(page, "thread")).toHaveValue("And then?");
});

// Sessions ------------------------------------------------------------------------------

test("sidebar_switches_sessions: each has its own arrangement, and what runs there goes on", async ({
  ws,
}) => {
  const { desk, session, project } = await talkIn(ws);
  const { page } = desk;
  await desk.terminalBy("Meta+d");
  await desk.script(
    "count.pl",
    `$| = 1; my $n = 0; while (1) { $n++; print "at $n\\n"; select(undef, undef, undef, 0.05) }`,
  );
  await desk.type("clear; exec perl ~/count.pl");
  await desk.terminalBy("Meta+Shift+d");
  const first = `[${SESSION}] | [Terminal 1] | [Terminal 2]`;
  await desk.shows(first);
  const here = await desk.settled();

  const other = await desk.another("Receipts");
  await ofSession(page, "Receipts").click();
  await other.shows("[Receipts, Session]");
  await other.terminalBy("Meta+d");
  const second = "[Receipts, Session] | [Terminal 3]";
  await other.shows(second);
  const stored = [here, await other.settled()];

  const count = async () =>
    Math.max(
      ...[
        ...(await screenOf(desk.terminal("Terminal 1"))).matchAll(/at (\d+)/g),
      ]
        .map(([, count]) => Number(count))
        .concat(0),
    );
  let last = 0;
  for (let times = 0; times < 5; times++) {
    await ofSession(page, "Payment step").click();
    await desk.shows(first);
    await expect.poll(count).toBeGreaterThan(last);
    last = await count();
    await ofSession(page, "Receipts").click();
    await other.shows(second);
    await expect(desk.terminal("Terminal 1")).toHaveCount(0);
  }
  expect(JSON.stringify([await desk.stored(), await other.settled()])).toBe(
    JSON.stringify(stored),
  );

  // The project goes on where the user was last.
  await ws.open("home");
  const ofProject = page.locator(".tree-project", { hasText: "checkout" });
  await ofProject.click();
  await other.shows(second);
  expect(await hash(page)).toContain(other.session);
  await ofSession(page, "Payment step").click();
  await desk.shows(first);
  await ws.open("home");
  await ofProject.click();
  await desk.shows(first);
  expect(await hash(page)).toContain(session);
  // Back leads to what was before it, and not to a page that nobody saw.
  await back(page);
  await expect.poll(() => hash(page)).toBe("#/home");

  // In one where nothing has begun yet there is the beginning of a session.
  const { channel_id } = await ws.call("project.get", { id: project });
  const { id } = await ws.call("project.create", {
    channel_id,
    name: "receipts app",
    workspace: { kind: "folder", path: await ws.folder("receipts") },
  });
  await page.locator(".tree-project", { hasText: "receipts app" }).click();
  await expect.poll(() => hash(page)).toBe(`#/projects/project/${id}/new`);
  await desk.shows("[New session, Session]");
});

test("session_switch_keeps_screens: a stream that nobody sees is there to the last cell", async ({
  ws,
}) => {
  const { desk } = await talkIn(ws);
  const { page } = desk;
  await desk.script(
    "stream.pl",
    `$| = 1; my $n = 0; until ($n >= 100 && -e "$ENV{HOME}/enough") { $n++; print "\\e[3", $n % 8, "mn$n.\\e[0m\\n"; select(undef, undef, undef, 0.02) } print "over: $n\\n"; sleep 60 while 1;`,
  );
  await desk.terminalBy("Meta+d");
  await desk.type("clear; exec perl ~/stream.pl");
  await desk.reads(/^n\d+\.$/m);
  const id = await refOf(desk, "terminal");
  const other = await desk.another("Receipts");
  await ofSession(page, "Receipts").click();
  await other.shows("[Receipts, Session]");
  await expect(page.locator(".terminal-pane")).toHaveCount(0);
  // All of the end of it comes while the other one is shown.
  await desk.script("enough", "");
  expect((await ws.call("terminal.get", { id })).state).toBe("running");
  await ofSession(page, "Payment step").click();
  const terminal = desk.terminal("Terminal 1");
  await desk.reads(/^over: \d+$/m, terminal);
  const after = await screenOf(terminal);
  const count = Number(/^over: (\d+)$/m.exec(after)?.[1]);
  // As it is without a gap: each line below the one before it, to the last one.
  const lines = after.split("\n").filter((it) => it !== "");
  expect(lines).toEqual([
    ...Array.from(
      { length: lines.length - 1 },
      (_, at) => `n${count - lines.length + 2 + at}.`,
    ),
    `over: ${count}`,
  ]);
  // One that never went away has the same in every cell.
  await ofSession(page, "Receipts").click();
  await other.shows("[Receipts, Session]");
  await ofSession(page, "Payment step").click();
  await expect.poll(() => screenOf(desk.terminal("Terminal 1"))).toBe(after);
});

test("new_session_creates_late: a session is there once something is said, and takes its tabs along", async ({
  ws,
}) => {
  const { desk, project } = await talkIn(ws);
  const { page } = desk;
  const count = async () =>
    (await ws.call("session.list", { project_id: project })).items.length;
  const plus = page.getByRole("link", { name: /^New session in .*checkout/ });
  await plus.click();
  await desk.shows("[New session, Session]");
  await expect(field(page)).toBeFocused();
  expect(await count()).toBe(1);

  // It is there again with what was written, and there is still no session.
  await field(page).fill("Where are the receipts?");
  await desk.terminalBy("Meta+d");
  await desk.type("x=kept");
  await desk.shows("[New session, Session] | [Terminal 1]");
  await ofSession(page, "Payment step").click();
  await desk.shows(`[${SESSION}]`);
  await plus.click();
  await desk.shows("[New session, Session] | [Terminal 1]");
  await expect(field(page)).toHaveValue("Where are the receipts?");
  expect(await count()).toBe(1);
  const taken = async () => {
    const place = { new: project };
    const { layout } = await ws.call("work_layout.get", { place });
    return tabsIn(layout).map((tab) => [tab.id, tab.kind]);
  };
  await expect.poll(async () => (await taken()).length).toBe(2);
  const before = await taken();

  await ws.script([{ text: ["In the drawer."] }]);
  await field(page).focus();
  await desk.press("Enter");
  await expect.poll(() => hash(page)).toMatch(/^#\/projects\/session\//);
  await expect(page.locator(".session-body")).toContainText("In the drawer.");
  await desk.shows("[Where are the receipts?, Session] | [Terminal 1]");
  expect(await count()).toBe(2);
  const id = (await hash(page)).split("/")[3] as string;
  const now = await ws.call("work_layout.get", { place: { session: id } });
  expect(tabsIn(now.layout).map((tab) => [tab.id, tab.kind])).toEqual(before);
  await desk.tab("Terminal 1").click();
  await desk.type("echo $x there");
  await desk.reads(/^kept there$/m);

  // The next one begins from nothing, and Back doesn't lead to the old one.
  await plus.click();
  await desk.shows("[New session, Session]");
  await expect(field(page)).toHaveValue("");
  await back(page);
  await expect.poll(() => hash(page)).toContain(id);
  expect(await count()).toBe(2);
});

// What is on a tab ----------------------------------------------------------------------

test("tab_names_safe: a title is a name, and changes no icon and no mark", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const path = () =>
    desk.tabs
      .first()
      .locator("svg")
      .evaluate((it) => it.innerHTML);
  const icon = await path();
  for (const title of ["Codex needs you", "🔔 waiting for you"]) {
    await ws.call("session.rename", { id: session, title });
    await desk.shows(`[${title}, Session]`);
    expect(await path()).toBe(icon);
    await expect(page.locator(".tab-mark")).toHaveCount(0);
    await expect(ofSession(page, title)).toHaveCount(1);
  }
  // One that turns around what follows never gets in. What a message has of it
  // is no name yet.
  const title = "pay\u{202e}txt.exe";
  await expect(
    ws.call("session.rename", { id: session, title }),
  ).rejects.toThrow("name_characters");
  const { id: other } = await ws.call("session.create", {
    project_id: desk.project,
  });
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", { session_id: other, text: title });
  await ws.quiet(other);
  await new Desk(ws, desk.project, other).show();
  await expect(desk.tabs).toHaveCount(1);
  expect(await desk.drawn()).not.toContain("\u{202e}");
  await expect(page.locator(".trail")).not.toContainText("\u{202e}");
  expect(await path()).toBe(icon);
});

test("header_meter_rule_in_pane: a calm meter gives up its number where the pane is small", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const { agent } = await ws.call("agent.create", {
    handle: "ivy",
    name: "Ivy",
    provider: "anthropic",
    model: "claude-haiku-4-5",
  });
  await ws.call("session.add_agent", {
    session_id: session,
    agent_id: agent.id,
  });
  // Of the 200,000 that it can read.
  const usage = { input: 172_000, output: 20, cache_read: 0, cache_write: 0 };
  await ws.script([{ text: ["Fine by me."], usage }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: "@ivy and you?",
  });
  await ws.quiet(session);
  await desk.terminalBy("Meta+d");
  const header = page.locator(".session-header");
  const chips = header.locator("button.context-chip");
  const width = () => header.evaluate((it) => it.clientWidth);
  /** Whose number can be seen. */
  const shown = () =>
    chips.evaluateAll((all) =>
      all
        .filter((it) => {
          const number = it.querySelector(".context-number");
          return (number?.clientWidth ?? 0) > 2;
        })
        .map((it) => it.querySelector("[title]")?.textContent),
    );
  /** What a screen reader says of each. */
  const said = async () => {
    await expect(chips).toHaveCount(3);
    await expect(
      header.getByRole("button", { name: /Ivy.*86% of what .*, nearly full/ }),
    ).toBeVisible();
    for (const name of [/Margo.*% of what it can read/, /Finch.*tokens? to/])
      await expect(header.getByRole("button", { name })).toBeVisible();
  };
  const { layout } = await desk.settled();
  if (!("split" in layout)) throw new Error("it was split");
  const { a, b } = layout.split;
  await desk.arrange(splitOf("row", a, b, 0.7));
  await expect.poll(width).toBeGreaterThan(640);
  await expect.poll(shown).toEqual(["Margo", "Finch", "Ivy"]);
  await said();
  await desk.arrange(splitOf("row", a, b, 0.5));
  await expect.poll(width).toBeLessThan(600);
  await expect.poll(shown).toEqual(["Ivy"]);
  await said();
});

test("terminals_home_layout: the screen of terminals is one place, for terminals", async ({
  ws,
}) => {
  const { desk, project, session } = await talkIn(ws);
  const { page } = desk;
  await page.getByRole("link", { name: "Terminals" }).click();
  await expect(page.getByText("No terminal is open here")).toBeVisible();
  expect(await hash(page)).toBe("#/terminals");
  await desk.terminalBy("Meta+t");
  await desk.shows("[Terminal 1]");
  await page.getByRole("button", { name: "New tab" }).click();
  const offered = await desk.menu.getByRole("menuitem").allInnerTexts();
  expect(offered.join("\n")).toMatch(/terminal/i);
  expect(offered.join("\n")).not.toMatch(/session|thread|plan|file/i);
  await desk.press("Escape");
  await expect
    .poll(async () => {
      const { layout } = await ws.call("work_layout.get", { place: "home" });
      return tabsIn(layout).map(({ kind }) => kind);
    })
    .toEqual(["terminal"]);
  // Where the terminals of a session were before, it is now itself.
  await page.evaluate((hash) => {
    location.hash = hash;
  }, `#/terminals/${project}/${session}`);
  await desk.shows(`[${SESSION}]`);
});

test("workspace_a11y_tokens: a session with a thread and a terminal, in every look", async ({
  ws,
}) => {
  const { desk, session } = await talkIn(ws);
  const { page } = desk;
  const refunds = await fork(ws, session, "Refunds");
  await fork(ws, session, "Apple Pay");
  await desk.terminalBy("Meta+d");
  await follow(desk, "thread", refunds);
  await desk.shows(`[${SESSION}] | Terminal 1 [Refunds, Thread]`);
  expect(await violations(page)).toEqual([]);

  // Everything that a click does can be done without one.
  await row(page, "Refunds").focus();
  await desk.press("ArrowDown");
  await expect(row(page, "Apple Pay")).toBeFocused();
  await desk.press("Meta+Enter");
  await desk.shows(
    `[${SESSION}] | Terminal 1 [Refunds, Thread] | [Apple Pay, Thread]`,
  );
  const last: Locator = desk.panels.filter({ hasText: "Apple Pay" }).last();
  await expect(last).toBeVisible();
  expect(await violations(page)).toEqual([]);
});
