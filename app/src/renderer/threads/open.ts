// Where a line of talk is shown when the user goes to it. The main line has the
// tab of its session. A thread has one tab at most, beside the session, and a
// thread tab can go from one thread to another. All of it is because of a click
// or a key: nothing that is said anywhere leads here.

import type { Message, Thread } from "@goober/protocol";
import type { MouseEvent } from "react";
import { showMessage } from "../chat/data/talk.ts";
import { explain } from "../nav/data/problems.ts";
import { listen } from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import type { Area } from "../workarea/data/area.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { tabFor, tabsOf } from "../workarea/layout/tree.ts";
import { openTab, turnTab } from "../workarea/open-tab.ts";
import type { Threads } from "./data/tree.ts";

const tabOf = (area: Area, thread: string | undefined, session: string) => {
  const { layout } = area.state();
  if (layout === undefined) return undefined;
  return tabFor(
    layout,
    thread === undefined
      ? { kind: "session", ref: session }
      : { kind: "thread", ref: thread },
  );
};

const tell = (job: Promise<unknown>): void => {
  job.catch((error) => toast({ text: explain(error) }));
};

/** In a tab of its own, beside the one that it was asked for in. */
function openBeside(session: string, thread: string, from?: string): void {
  const area = areaOf({ session });
  const tab = tabOf(area, from, session) ?? tabOf(area, undefined, session);
  const where = tab ? { beside: tab.id } : "pane_in_use";
  // The user has asked for it, so they are taken there.
  tell(openTab("thread", thread, where, { area, keyboard: true }));
}

/** In a tab of its own beside its session, such as one that has just begun. */
export const openThread = ({ session_id, id }: Thread): void =>
  openBeside(session_id, id);

/** In a tab of its own, side by side with the thread in whose tab this is. */
export const openApart = (
  session: string,
  thread: string,
  from: string | undefined,
): void => openBeside(session, thread, from);

/**
 * Go to a line. From the tab of a thread to another one that has no tab, it is
 * shown in that tab.
 */
export function openLine(
  session: string,
  thread: string | undefined,
  from: string | undefined,
): void {
  const area = areaOf({ session });
  const there = tabOf(area, thread, session);
  const here = from === undefined ? undefined : tabOf(area, from, session);
  if (there !== undefined) tell(area.goTo(there.id, true));
  else if (thread === undefined) return;
  else if (here) tell(turnTab(here.id, { kind: "thread", ref: thread }, area));
  else openBeside(session, thread);
}

/**
 * For a link to a line that is in the tab of `from`, or of the main line. With
 * Command it opens in a tab of its own, as in a browser.
 */
export const toLine =
  (session: string, thread: string | undefined, from: string | undefined) =>
  (event: MouseEvent): void => {
    if (event.shiftKey || event.altKey || event.ctrlKey) return;
    event.preventDefault();
    if (event.metaKey && thread !== undefined) openApart(session, thread, from);
    else openLine(session, thread, from);
  };

/** The same, to a message in it. */
export function openMessage(
  { id, place, session_id, thread_id }: Message,
  from: string | undefined,
): void {
  const thread = thread_id ?? undefined;
  openLine(session_id, thread, from);
  if (place !== null)
    showMessage({ session: session_id, thread }, { id, place });
}

// The thread that was shown last --------------------------------------------------

/** By its session. Of this window alone, and in no file. */
const last = new Map<string, string>();
listen((message) => {
  if (message.push === "event" && message.kind === "session.purged")
    last.delete(message.entity_id);
});

/** Its tab is in front. */
export const noteShown = (session: string, thread: string): void => {
  last.set(session, thread);
};

/**
 * Go to the threads of a session: to the thread tab that was used last, or to a
 * tab with the thread that was shown last, or with the newest one that is open.
 * False when the session has none.
 */
export function openThreads(session: string, threads: Threads): boolean {
  const area = areaOf({ session });
  const { layout, used } = area.state();
  const tabs = layout
    ? tabsOf(layout).filter(({ kind }) => kind === "thread")
    : [];
  const tab =
    used.flatMap((id) => tabs.find((tab) => tab.id === id) ?? [])[0] ??
    tabs.find(({ ref }) => ref === last.get(session)) ??
    tabs[0];
  if (tab !== undefined) {
    tell(area.goTo(tab.id, true));
    return true;
  }
  const all = [...threads.values()];
  const thread =
    threads.get(last.get(session) ?? "") ??
    all.findLast(({ status }) => status === "open") ??
    all.at(-1);
  if (thread === undefined) return false;
  openThread(thread);
  return true;
}
