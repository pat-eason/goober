// The list on Home for as long as Home is open: what of it is on the screen, and
// which item is open.

import type { Inbox } from "@goober/protocol";
import {
  useEffect,
  useEffectEvent,
  useState,
  useSyncExternalStore,
} from "react";
import { goTo, HOME, placeOf } from "../nav/places.ts";
import { parseRoute } from "../shell/routes.ts";
import { type Drawn, drawnOf, followed, nextAfter } from "./data/drawn.ts";
import { readInbox, useInbox } from "./data/inbox.ts";
import { visit } from "./visit.ts";

// Going there from elsewhere ---------------------------------------------------

/** An item that somebody wants to see. Without an id it is the first one. */
interface Wanted {
  id: string | undefined;
}

let wanted: Wanted | undefined;
const wanting = new Set<() => void>();

function want(id: string | undefined): void {
  wanted = { id };
  for (const each of [...wanting]) each();
}

function isHome(): boolean {
  const { screen, rest } = parseRoute(location.hash);
  // The app opens there without an address.
  return (screen === HOME || screen === "") && rest.length === 0;
}

/** An item is on the list again. Whoever is on Home gets to it, and only they. */
export function showAgain(id: string): void {
  if (wanting.size > 0) want(id);
}

/** Open Home with this item open and the keyboard in it. */
export function showWaiting(id?: string): void {
  want(id);
  if (!isHome()) visit(() => goTo(placeOf.home));
}

/** Whether somebody comes here for an item, and not for the message box. */
export const isWanted = (): boolean => wanted !== undefined;

// Going away and coming back ---------------------------------------------------

/** The item that the user is at. Undefined while they are at something else. */
let inFront: string | undefined;
/** The one that is about to be. Somebody can ask for the next one before it is. */
let comesNext: string | undefined;
export const itemInFront = (): string | undefined => comesNext ?? inFront;

/** The browser keeps it with the step that led to Home, for the way back to it. */
const asLeft = (): string | undefined =>
  (history.state as { waiting?: string } | null)?.waiting;

// Looking at it ----------------------------------------------------------------

function watchFront(changed: () => void): () => void {
  window.addEventListener("focus", changed);
  window.addEventListener("blur", changed);
  return () => {
    window.removeEventListener("focus", changed);
    window.removeEventListener("blur", changed);
  };
}

/** Whether this window has the keyboard. Otherwise nobody is using it. */
const useIsInFront = (): boolean =>
  useSyncExternalStore(watchFront, () => document.hasFocus());

interface State {
  /**
   * The list as it was when the user last did something with it. What is in it
   * is as it was last.
   */
  read: Inbox | undefined;
  /** The item that they opened, or that came after the one they answered. */
  opened: string | undefined;
  /** It is still there when the last item is gone, and says so. */
  stays: boolean;
}

export interface List {
  /** Undefined until it is known. */
  now: Inbox | undefined;
  drawn: Drawn;
  opened: string | undefined;
  /** False for a moment when the app starts. Home waits for it. */
  isKnown: boolean;
  /** Whether it is on the page at all. */
  isShown: boolean;
  /** Goes up whenever the keyboard belongs into the item that is open. */
  turn: number;
  open: (id: string) => void;
  /**
   * Take in what came since. `open` is the item that stays open, and `to` how it is
   * after something that the user has just done, which the page may not know yet.
   */
  update: (open: string | undefined, to?: Inbox) => void;
  /** An item was answered, or it is over and the user has seen that. */
  goOn: (from: string, now: Inbox) => void;
}

const NONE: Drawn = { items: [], more: [] };
/** After so long Home opens without knowing, and says it once it knows. */
const LATE_MS = 1_500;
const UNKNOWN: Inbox = {
  count: { open: 0, stopped: 0, later: 0 },
  items: [],
  later: [],
};

/** `isBusy` while there is a text that the user has begun, below the list. */
export function useList(isBusy: boolean): List {
  const now = useInbox();
  const isInFront = useIsInFront();
  const [kept, setState] = useState<State>(() => {
    // Whoever comes back finds it with the same item open.
    const left = asLeft();
    const isThere = now?.items.some(({ id }) => id === left) ?? false;
    return { read: now, opened: isThere ? left : undefined, stays: false };
  });
  const [turn, setTurn] = useState(kept.opened === undefined ? 0 : 1);
  let state = kept;
  // While they look somewhere else there is nothing that could move away from
  // under their hand, and they come back to how it is, with the same item open.
  // But a list doesn't come between them and a text that they have begun.
  const hasList = kept.stays || (kept.read?.items.length ?? 0) > 0;
  const isAway = !isInFront && (hasList || !isBusy);
  if (now && now !== kept.read && (kept.read === undefined || isAway)) {
    const last = kept.opened ?? kept.read?.items[0]?.id;
    const isThere = now.items.some(({ id }) => id === last);
    state = { read: now, opened: isThere ? last : undefined, stays: false };
    setState(state);
  } else if (now && kept.read) {
    const read = followed(kept.read, now);
    if (read !== kept.read) {
      state = { ...kept, read };
      setState(state);
    }
  }
  const { read, opened, stays } = state;

  const isKnown = read !== undefined;
  useEffect(() => {
    if (isKnown) return;
    const goOn = () =>
      setState((state) => ({ ...state, read: state.read ?? UNKNOWN }));
    const timer = setTimeout(goOn, LATE_MS);
    return () => clearTimeout(timer);
  }, [isKnown]);

  const show = (read: Inbox | undefined, opened: string | undefined) => {
    setState({ read, opened, stays: true });
    setTurn((turn) => turn + 1);
  };
  const come = useEffectEvent(() => {
    const inbox = readInbox();
    if (wanted === undefined || inbox === undefined) return;
    const { id } = wanted;
    wanted = undefined;
    const item = inbox.items.find((item) => item.id === id) ?? inbox.items[0];
    if (!item) return;
    if (item.id !== inFront) comesNext = item.id;
    show(inbox, item.id);
  });
  useEffect(() => {
    const look = () => come();
    wanting.add(look);
    return () => {
      wanting.delete(look);
      comesNext = undefined;
    };
  }, []);
  // Whoever comes before the list is there waits for it.
  const isThere = now !== undefined;
  useEffect(() => {
    if (isThere) come();
  }, [isThere]);

  const drawn = read && now ? drawnOf(read, now) : NONE;
  const open =
    drawn.items.find(({ item }) => item.id === opened) ?? drawn.items[0];
  // Before they have gone to it, the first one is only open to be seen.
  const isAt = turn > 0 ? open?.item.id : undefined;
  useEffect(() => {
    inFront = isAt;
    if (isAt !== undefined) comesNext = undefined;
    if (isAt !== undefined && isHome())
      history.replaceState({ ...history.state, waiting: isAt }, "");
    return () => {
      inFront = undefined;
    };
  }, [isAt]);

  return {
    now,
    drawn,
    opened: open?.item.id,
    isKnown,
    isShown: stays || (read?.items.length ?? 0) > 0,
    turn,
    open: (id) => show(read, id),
    update: (id, to = now) => show(to, id),
    goOn: (from, now) => show(now, read && nextAfter(from, read, now)),
  };
}
