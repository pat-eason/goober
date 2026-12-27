// Command and U: to the next thing that waits for the user, from every screen and
// over a terminal, where Command is never for the program. It leads to where it
// is answered: to its terminal for a coding run, to their chat for agents that
// are held, to the plan for suggested tasks, and to Home for everything else, with
// that item open. Nothing is answered on the way and nothing is typed.
//
// The order is the engine's, and after the last one comes the first.

import type { Inbox, InboxItem } from "@goober/protocol";
import { explain } from "../nav/data/problems.ts";
import {
  closeSearch,
  openDialog,
  sayInDialog,
  useSearchState,
} from "../search/open.ts";
import { goToTab, wayToProgram } from "../session/address.ts";
import { toast } from "../settings/parts/messages.ts";
import { areaOnDisplay } from "../workarea/data/areas.ts";
import { frontOf, stackOf, tabFor } from "../workarea/layout/tree.ts";
import { nextAfter } from "./data/drawn.ts";
import { inboxNow } from "./data/now.ts";
import { answeredIn } from "./places.ts";
import { isWanted, itemInFront, showWaiting } from "./view.ts";
import { visit } from "./visit.ts";
import {
  IS_OVER,
  NEXT_LATER,
  NOT_SHOWN,
  NOTHING,
  NOTHING_ELSE,
} from "./words.ts";

/** Where this led the last time. */
interface Led {
  item: InboxItem;
  /** How the list was then, for who comes after one that was answered. */
  list: Inbox;
  /** The user is not there yet. */
  isOnTheWay: boolean;
  /** The address right after that. What is there can still be on its way. */
  hash: string | undefined;
}

let last: Led | undefined;
/** Each time has a number. Only the last one counts. */
let turn = 0;

function isInFront(item: InboxItem): boolean {
  const tab = answeredIn(item);
  const state = areaOnDisplay()?.state();
  if (tab === undefined || state?.layout === undefined) return false;
  const front = frontOf(stackOf(state.layout, state.inUse));
  return front !== undefined && tabFor(state.layout, tab)?.id === front.id;
}

/** The item that the user is at. It can be over by now. */
function hereIn(items: readonly InboxItem[]): string | undefined {
  if (last !== undefined) {
    const { item, isOnTheWay, hash } = last;
    const isComing = answeredIn(item) ? location.hash === hash : isWanted();
    if (isOnTheWay || isComing) return item.id;
  }
  const inFront = itemInFront() ?? items.find(isInFront)?.id;
  if (inFront !== undefined) return inFront;
  return last && isInFront(last.item) ? last.item.id : undefined;
}

export async function goToNext(): Promise<void> {
  turn += 1;
  const mine = turn;
  const isLast = () => mine === turn;
  try {
    const now = await inboxNow();
    if (!isLast()) return;
    const [first] = now.items;
    if (first === undefined) {
      toast({ text: NOTHING });
      return;
    }
    const here = hereIn(now.items);
    const isThere = now.items.some(({ id }) => id === here);
    const then = !isThere && last?.item.id === here ? last?.list : now;
    const next =
      here === undefined ? first.id : nextAfter(here, then ?? now, now);
    // The only one, and they are there. The keyboard can be somewhere else.
    if (next === undefined) toast({ text: NOTHING_ELSE });
    const item = now.items.find(({ id }) => id === next) ?? first;
    await goTo(item, now, isLast);
  } catch (error) {
    if (isLast()) toast({ text: explain(error) });
  }
}

/** To this one, for whoever clicked on what macOS showed of it. */
export async function goToItem(id: string): Promise<void> {
  if (!clearTheWay()) return;
  turn += 1;
  const mine = turn;
  const isLast = () => mine === turn;
  try {
    const now = await inboxNow();
    if (!isLast()) return;
    const item = now.items.find((each) => each.id === id);
    if (item === undefined) {
      // It was answered somewhere else meanwhile. The rest is on Home.
      toast({ text: IS_OVER });
      if (now.items.length > 0) showWaiting();
    } else await goTo(item, now, isLast);
  } catch (error) {
    if (isLast()) toast({ text: explain(error) });
  }
}

async function goTo(
  item: InboxItem,
  list: Inbox,
  isLast: () => boolean,
): Promise<void> {
  const led: Led = { item, list, isOnTheWay: true, hash: undefined };
  last = led;
  const from = location.hash;
  try {
    const tab = answeredIn(item);
    if (tab === undefined) showWaiting(item.id);
    else if (tab.kind === "coding_run") {
      const go = await wayToProgram(tab.kind, tab.ref, tab.project);
      // The user can have gone somewhere else meanwhile.
      if (isLast() && location.hash === from) visit(go);
    } else visit(() => goToTab(tab.session, tab));
    led.hash = location.hash;
  } finally {
    led.isOnTheWay = false;
  }
}

/** Away with what can be in front of everything. False when it has to stay. */
function clearTheWay(): boolean {
  // What is asked in a window of the app would be left behind without an answer.
  if (useSearchState.getState().open) closeSearch();
  else if (openDialog()) {
    sayInDialog(NEXT_LATER);
    return false;
  }
  for (const menu of document.querySelectorAll<HTMLElement>(":popover-open"))
    menu.hidePopover();
  return true;
}

export function pressNext(): void {
  if (clearTheWay()) void goToNext();
}

const isForNext = (event: KeyboardEvent): boolean =>
  event.key.toLowerCase() === "u" &&
  event.metaKey &&
  !event.altKey &&
  !event.ctrlKey &&
  !event.shiftKey;

/** Called once, when the page begins. */
export function listenForNext(): void {
  window.addEventListener(
    "keydown",
    (event) => {
      if (!isForNext(event)) return;
      // The menu has the same keys, and gets what the page does not take.
      event.preventDefault();
      event.stopImmediatePropagation();
      if (!event.repeat) pressNext();
    },
    { capture: true },
  );
  window.goober.onMenu((choice) => {
    if (choice === "next_waiting") pressNext();
  });
}

/**
 * Called once, when the page has gone to where it begins. A window can have been
 * opened by the click.
 */
export function listenForNotified(): void {
  window.goober.onNotified((what) => {
    if ("show" in what) void goToItem(what.show);
    else toast({ text: NOT_SHOWN });
  });
}
