// Brings about what waits for the user, for tests of the list of it: agents that
// ask or are held back, a setup that failed, and coding runs. All of it comes
// from the engine as it would in use, and nothing is put into the list by hand.

import type { Inbox, InboxItem } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { expect } from "./goober.ts";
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
  const main_path = await checkout(ws, "gifts");
  const { repository } = await ws.call("repository.add", { main_path });
  const { id } = repository;
  await ws.call("repository.set_setup", { id, setup_command });
  await ws.call("project.create", {
    channel_id: channel,
    name,
    workspace: { kind: "worktree", repository_id: id, setup: "run" },
  });
  return waitsFor(ws, "setup_failed");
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

/** A button for an answer, once it takes a click. */
export async function answerOn(page: Page, name: string): Promise<Locator> {
  const button = itemOn(page).getByRole("button", { name });
  await expect(button).toHaveAttribute("data-ready", "true");
  return button;
}
