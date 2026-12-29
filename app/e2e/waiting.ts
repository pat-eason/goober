// Brings about what waits for the user, for tests of the list of it: agents that
// ask or are held back, a setup that failed, and coding runs. All of it comes
// from the engine as it would in use, and nothing is put into the list by hand.

import type {
  Inbox,
  InboxItem,
  MergePreview,
  Versioned,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import { expect } from "./goober.ts";
import { quietShell } from "./terminals.ts";
import { installTool } from "./tools.ts";
import { checkout, type Workspace } from "./workspace.ts";

/** What an agent writes to ask for a decision. */
export const asking = (question: string, ...lines: string[]): string =>
  ["Yours.", "", `DECISION: ${question}`, ...lines].join("\n");

/** An agent brings the user a question. Resolves once it is on the list. */
export async function askDecision(
  ws: Workspace,
  session_id: string,
  question: string,
  lines = ["- Red", "- Blue"],
): Promise<InboxItem> {
  await ws.script([{ text: [asking(question, ...lines)] }]);
  await ws.call("session.send_message", { session_id, text: "@margo ask" });
  await ws.quiet(session_id);
  const { items } = await ws.call("inbox.items", {});
  const item = items.find(
    ({ detail }) =>
      "decision" in detail &&
      detail.decision.question !== "purged" &&
      detail.decision.question.text === question,
  );
  if (item === undefined) throw new Error(`nobody was asked: ${question}`);
  return item;
}

/** A reply that may cost more than the user has allowed waits for a yes. */
export async function askToSpend(
  ws: Workspace,
  session_id: string,
): Promise<InboxItem> {
  await ws.call("limits.set", { burst_ask: { micro_usd: 100 } });
  await ws.call("session.send_message", { session_id, text: "@margo go on" });
  return waitsFor(ws, "burst_asks");
}

/** A project whose setup ends with an error. Resolves once it is on the list. */
export async function failSetup(
  ws: Workspace,
  channel: string,
  name = "Gift cards",
  setup_command = "echo no such thing; exit 3",
): Promise<InboxItem> {
  const main_path = await checkout(ws, name.replaceAll(" ", "-"));
  const { repository } = await ws.call("repository.add", { main_path });
  const { id } = repository;
  await ws.call("repository.set_setup", { id, setup_command });
  await ws.call("project.create", {
    agent_reading: false,
    channel_id: channel,
    name,
    workspace: { kind: "worktree", repository_id: id, setup: "run" },
  });
  return waitsFor(ws, "setup_failed");
}

/** A thread that came back to its session with all it has, which is news. */
export async function mergeThread(
  ws: Workspace,
  session_id: string,
  title: string,
): Promise<string> {
  const say = async (text: string, thread_id?: string) => {
    await ws.script([{ text: ["Yes."] }]);
    const line = thread_id === undefined ? {} : { thread_id };
    await ws.call("session.send_message", { session_id, ...line, text });
    const { messages } = await ws.quiet(session_id, thread_id);
    return messages.at(-1)?.id as string;
  };
  const at_message_id = await say("@margo Is that so?");
  const params = { session_id, at_message_id, title };
  const { id } = await ws.call("thread.fork", params);
  await say("@margo Really?", id);
  const outcome = await ws.goober.call("thread.merge.preview", { id });
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  const { seq } = outcome.result as Versioned<MergePreview>;
  const how = { mode: "full", into_thread_id: null } as const;
  await ws.call("thread.merge.confirm", { id, seq, how });
  return id;
}

/** Until one of this kind is on the engine's list. */
export async function waitsFor(
  ws: Workspace,
  kind: InboxItem["kind"],
): Promise<InboxItem> {
  let found: InboxItem | undefined;
  await expect
    .poll(async () => {
      const { items } = await ws.call("inbox.items", {});
      found = items.find((item) => item.kind === kind);
      return found !== undefined;
    })
    .toBe(true);
  return found as InboxItem;
}

export const inboxOf = (ws: Workspace): Promise<Inbox> =>
  ws.call("inbox.items", {});

// On the screen ----------------------------------------------------------------

export const listOn = (page: Page): Locator => page.locator(".home-waiting");
/** The one that is open. */
export const itemOn = (page: Page): Locator => page.locator(".waiting-item");
/** Those that are closed. */
export const linesOn = (page: Page): Locator => page.locator(".waiting-line");
/** In the top bar. */
export const countOn = (page: Page): Locator =>
  page.locator("[data-waiting-count]");
/** The question of the open one, or what it is. */
export const headingOn = (page: Page): Locator =>
  itemOn(page).getByRole("heading");
export const toastOn = (page: Page): Locator => page.locator(".toast");

/**
 * Whether the agent goes on with the answer. As long as it does, an answer takes a
 * click. What is chosen here goes for the questions after it too.
 */
export const goesOnIn = (place: Locator): Locator =>
  place.getByRole("checkbox", { name: /^Let .*go on with your answer/ });

/** Everything is set up, and the user is not on Home, where a list would wait. */
export async function talkAway(
  ws: Workspace,
): ReturnType<Workspace["answered"]> {
  const talk = await ws.answered();
  await ws.open("agents");
  return talk;
}

/**
 * The same with coding tools and a work area. The user is in the session, and its
 * agents answer.
 */
export async function deskAway(ws: Workspace): Promise<Desk> {
  await quietShell(ws.goober);
  await installTool(ws);
  const { session, project } = await ws.answered("Payment step");
  const desk = new Desk(ws, project, session);
  await desk.show();
  return desk;
}

/** Choose something from the menu of the Mac. No key gets there from a test. */
export function chooseInMenu(ws: Workspace, id: string): Promise<void> {
  return ws.goober.app.evaluate(({ Menu }, id) => {
    const item = Menu.getApplicationMenu()?.getMenuItemById(id);
    if (!item) throw new Error(`no ${id} in the menu`);
    item.click();
  }, id);
}

/**
 * Home, once the window knows of all that waits. What it hears of later doesn't
 * move into the list by itself, and that is for other tests.
 */
export async function goHome(ws: Workspace): Promise<void> {
  const { open } = (await inboxOf(ws)).count;
  await expect(countOn(ws.page)).toHaveAttribute(
    "data-waiting-count",
    `${open}`,
  );
  await ws.open("home");
}

/** Come for what waits, by the number in the top bar. */
export async function come(page: Page): Promise<void> {
  await countOn(page).click();
  await expect(itemOn(page)).toBeFocused();
}

/** A button for an answer, once it takes a click. */
export async function answerOn(page: Page, name: string): Promise<Locator> {
  const button = itemOn(page).getByRole("button", { name });
  await expect(button).toHaveAttribute("data-ready", "true");
  return button;
}
