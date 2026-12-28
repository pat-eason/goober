// The address of what is on display in a session, and the way back to it.
//
// - Going to another tab is a step, which Back undoes. Everything else that
//   changes the page only changes what the last step is remembered as: moving
//   and closing tabs, going from one pane to the next, and what others do.
// - A step remembers which tabs were in front. Going back brings those to the
//   front again. It opens nothing, closes nothing and moves nothing, so a step
//   to a tab that was closed since is left out.
// - An address that comes from somewhere else has nothing to remember. It leads
//   to the tab that it names, and without one to the session as it was left.

import type { DrawerPart, TabKind } from "@goober/protocol";
import { useEffect } from "react";
import { showInDrawer, takeKeys } from "../drawer/wanted.ts";
import { explain, explainCode, hasCode } from "../nav/data/problems.ts";
import {
  goTo,
  MAIN,
  NEW,
  PLAN,
  PROJECTS,
  placeOf,
  RUN,
  THREADS,
} from "../nav/places.ts";
import { toast } from "../settings/parts/messages.ts";
import { call } from "../shell/engine.ts";
import { addressOf, parseRoute } from "../shell/routes.ts";
import { TERMINALS } from "../terminal/place.ts";
import { knownThreads } from "../threads/data/threads.ts";
import { openThreads } from "../threads/open.ts";
import type { Area } from "../workarea/data/area.ts";
import { areaOf } from "../workarea/data/areas.ts";
import {
  bringBack,
  isSameSight,
  type Seen,
  seenIn,
} from "../workarea/layout/seen.ts";
import {
  frontOf,
  stackOf,
  stackWith,
  tabFor,
} from "../workarea/layout/tree.ts";
import { openTab } from "../workarea/open-tab.ts";
import {
  type Opened,
  openedIn,
  planView,
  showView,
  watchViews,
} from "../workarea/plan/view.ts";
import { lastSessionOf } from "./last.ts";

/** What a tab is called in an address, before its id. */
const WORDS: Record<TabKind, string> = {
  session: MAIN,
  thread: "thread",
  terminal: "terminal",
  coding_run: "run",
  plan: PLAN,
  file: "file",
};
const KINDS = new Map(
  Object.entries(WORDS).map(([kind, word]) => [word, kind as TabKind]),
);

/** Where an address leads. `as_left` is also for one that nobody knows. */
export type Wish =
  | "as_left"
  | "threads"
  | {
      kind: TabKind;
      ref: string | undefined;
      /** One thing of the plan, on all of its tab. */
      opened?: Opened;
    };

/** From what comes after the id of the session. */
export function wishOf([word = "", ref, id]: readonly string[]): Wish {
  if (word === THREADS) return "threads";
  const kind = KINDS.get(word);
  if (kind === undefined) return "as_left";
  // There is one of each in a session, and it is the session's.
  const { opened } = (kind === "plan" && openedIn(`${ref}/${id ?? ""}`)) || {};
  if (opened) return { kind, ref: undefined, opened };
  if (kind === "session" || kind === "plan") return { kind, ref: undefined };
  return ref === undefined ? "as_left" : { kind, ref };
}

/** The session by itself is where its own tab is. */
export function addressOfTab(
  session: string,
  { kind, ref }: { kind: TabKind; ref: string | null },
  opened?: Opened,
): string {
  if (kind === "session" || ref === null) return placeOf.session(session);
  if (kind === "plan") {
    const { what, id } = openedIn(opened ?? "") ?? {};
    if (id === undefined) return placeOf.plan(session);
    return what === RUN
      ? placeOf.askedFor(session, id)
      : placeOf.document(session, id);
  }
  return addressOf(PROJECTS, "session", session, WORDS[kind], ref);
}

const GONE = "This thread isn't here. It may never have been, or not any more.";
const NO_THREADS = "This session has no threads yet.";

/** Where the user works: in what a tab shows, and in any field. */
const WORKS = ".work-panel, input, textarea";

/** In what the browser keeps of a step. */
interface Kept {
  goober?: Seen;
}

const isMine = (hash: string, area: Area): boolean => {
  const { place } = area;
  const { screen, rest } = parseRoute(hash);
  const [what, id, part] = rest;
  if (screen !== PROJECTS || place === "home") return false;
  return "new" in place
    ? what === "project" && id === place.new && part === NEW
    : what === "session" && id === place.session && part !== "settings";
};

/**
 * Keeps the address of the window at what this area shows, and follows it when
 * the user goes to another one. `from` is what had the keyboard when they set
 * out: if they are somewhere else by now, it stays there.
 */
export function useAddress(area: Area, from: Element | null): void {
  // biome-ignore lint/correctness/useExhaustiveDependencies: only when it opens.
  useEffect(() => {
    const stop = follow(area, from);
    return stop;
  }, [area]);
}

function follow(area: Area, from: Element | null): () => void {
  const { place } = area;
  const session =
    place !== "home" && "session" in place ? place.session : undefined;
  let turns = area.state().turns;
  /** What was on display when it was last noted. */
  let last: Seen | undefined;
  /** The step that was taken in last, and where it is among the others. */
  let step: string | undefined;
  let at = -1;
  /** What is changed now comes from the address. */
  let isFollowing = false;
  /** Each way to somewhere has a number. Only the last one counts. */
  let way = 0;
  /** The one that waits for an answer of the engine. */
  let asking: number | undefined;

  const noteStep = () => {
    step = navigation.currentEntry?.id;
    at = navigation.currentEntry?.index ?? -1;
  };

  /** What is on display, with what is opened in the plan. */
  const sight = (seen = seenIn(area.state())): Seen | undefined => {
    if (!seen || session === undefined || !hasPlan(seen)) return seen;
    const { opened } = openedIn(planView(session)) ?? {};
    return opened === undefined ? seen : { ...seen, opened };
  };

  const note = (isStep: boolean) => {
    const seen = sight();
    if (seen === undefined) return;
    last = seen;
    const address =
      session === undefined
        ? location.hash
        : addressOfTab(session, seen.use, seen.opened);
    const kept: Kept = { goober: seen };
    if (isStep) history.pushState(kept, "", address);
    else if (
      location.hash !== address ||
      JSON.stringify(history.state) !== JSON.stringify(kept)
    )
      history.replaceState(kept, "", address);
    noteStep();
  };

  const changed = (hasTurned = area.state().turns > turns) => {
    turns = area.state().turns;
    // A step that nobody has looked at yet is not to be written over.
    const isThere =
      isMine(location.hash, area) && navigation.currentEntry?.id === step;
    if (isFollowing || !isThere) return;
    const seen = sight();
    if (seen === undefined) return;
    const isStep = hasTurned && last !== undefined && !isSameSight(last, seen);
    if (hasTurned) way += 1;
    note(isStep);
  };

  /** Do what an address says. It is no step of its own. */
  const quietly = (go: () => void) => {
    isFollowing = true;
    try {
      go();
    } finally {
      isFollowing = false;
      turns = area.state().turns;
    }
    note(false);
  };

  const arrive = (isFirst: boolean) => {
    const now = navigation.currentEntry;
    if (!isMine(location.hash, area) || (!isFirst && now?.id === step)) return;
    const back = (now?.index ?? 0) < at;
    noteStep();
    way += 1;
    const isLast = isTheLast(way);
    const start = isFirst ? from : document.activeElement;
    const kept = (history.state as Kept | null)?.goober;
    if (kept !== undefined) comeBack(kept, start, isFirst, back);
    else {
      const { rest } = parseRoute(location.hash);
      const wish = session === undefined ? "as_left" : wishOf(rest.slice(2));
      void goAfter(wish, start, isLast);
    }
  };

  const isTheLast = (mine: number) => () => mine === way;

  const front = () => {
    const { layout, inUse } = area.state();
    return layout && frontOf(stackOf(layout, inUse));
  };
  /** On the way back a document is opened again, or it is not. */
  const showSeen = ({ opened, ...seen }: Seen) => {
    if (session !== undefined && hasPlan(seen)) showOpened(session, opened);
  };
  /** What has an address of its own is not there without that. */
  const showOpened = (session: string, opened: Opened | undefined) => {
    if (opened !== undefined) showView(session, opened);
    else if (openedIn(planView(session)) !== undefined)
      showView(session, "page");
  };
  const asLeft = (start: Element | null) =>
    quietly(() => {
      const tab = front();
      const isForDrawer = takeKeys(session);
      if (tab && !isForDrawer && isFree(start)) area.turnTo(tab);
    });
  const show = (id: string, start: Element | null) =>
    quietly(() => void area.goTo(id, isFree(start)).catch(say));

  const comeBack = (
    seen: Seen,
    start: Element | null,
    isFirst: boolean,
    back: boolean,
  ) => {
    const now = area.state();
    const layout = now.layout && bringBack(now.layout, seen);
    const use = layout && tabFor(layout, seen.use);
    const pane = use && stackWith(layout, use.id);
    const then =
      pane &&
      seenIn({
        ...now,
        layout,
        inUse: pane.id,
        filled: now.filled === pane.id ? pane.id : undefined,
      });
    const { opened } = seen;
    const isSame =
      last &&
      then &&
      isSameSight(last, hasPlan(then) ? { ...then, opened } : then);
    if (!isFirst && (then === undefined || isSame)) {
      if (back ? navigation.canGoBack : navigation.canGoForward) {
        history.go(back ? -1 : 1);
        return;
      }
    }
    if (use === undefined) return asLeft(start);
    quietly(() => {
      showSeen(seen);
      area.change((now) => bringBack(now, seen), { again: true }).catch(say);
      void area.goTo(use.id, isFree(start)).catch(say);
    });
  };

  const goAfter = async (
    wish: Wish,
    start: Element | null,
    isLast: () => boolean,
  ) => {
    if (session === undefined || wish === "as_left") return asLeft(start);
    const answer = async <T>(of: Promise<T>): Promise<T> => {
      asking = way;
      try {
        return await of;
      } finally {
        if (isLast()) asking = undefined;
      }
    };
    if (wish === "threads") {
      const threads = await answer(knownThreads(session));
      if (!isLast()) return;
      quietly(() => {
        if (!openThreads(session, threads)) toast({ text: NO_THREADS });
      });
      return;
    }
    const { kind, opened } = wish;
    if (kind === "plan") quietly(() => showOpened(session, opened));
    // Without one it is the session's own, or its plan.
    const ref = wish.ref ?? session;
    const { layout } = area.state();
    const tab = layout && tabFor(layout, { kind, ref });
    if (tab) return show(tab.id, start);
    // A file is opened by its path, so one without a tab was closed since.
    if (kind === "session" || kind === "file") return asLeft(start);
    const open = () =>
      quietly(() => {
        const keyboard = isFree(start);
        openTab(kind, ref, "pane_in_use", { area, keyboard }).catch((error) =>
          say(error, kind),
        );
      });
    if (kind === "plan") return open();
    try {
      const other = await answer(
        kind === "thread"
          ? otherOfThread(ref, session)
          : otherOfProgram(kind, ref, session),
      );
      if (!isLast()) return;
      if (other !== undefined) return location.replace(other);
      open();
    } catch (error) {
      if (!isLast()) return;
      say(error, kind);
      asLeft(start);
    }
  };

  // Whoever clicks or types in a tab while an address waits has gone on. Nothing
  // may open over that any more.
  const wentOn = ({ target }: Event) => {
    if (asking !== way || !isMine(location.hash, area)) return;
    if (!(target instanceof Element) || !target.closest(WORKS)) return;
    way += 1;
    note(false);
  };

  const moved = () => arrive(false);
  window.addEventListener("popstate", moved);
  window.addEventListener("hashchange", moved);
  window.addEventListener("pointerdown", wentOn, true);
  window.addEventListener("keydown", wentOn, true);
  const stop = area.watch(() => changed());
  const stopViews = watchViews(() => changed(true));
  arrive(true);
  return () => {
    way += 1;
    stop();
    stopViews();
    window.removeEventListener("pointerdown", wentOn, true);
    window.removeEventListener("keydown", wentOn, true);
    window.removeEventListener("popstate", moved);
    window.removeEventListener("hashchange", moved);
  };
}

const hasPlan = ({ tabs }: Pick<Seen, "tabs">): boolean =>
  tabs.some(({ kind }) => kind === "plan");

/** Whether the keyboard is where it was, and not with something else by now. */
function isFree(start: Element | null): boolean {
  const { activeElement: now } = document;
  return (
    now === null ||
    now === document.body ||
    now === start ||
    now.matches("main")
  );
}

function say(error: unknown, kind?: TabKind): void {
  const isGone =
    hasCode(error, "thread_not_found") || hasCode(error, "tab_not_found");
  if (kind === "thread" && isGone) toast({ text: GONE });
  else if (kind === "terminal" && isGone)
    toast({ text: explainCode("terminal_not_found") });
  else if (kind === "coding_run" && isGone)
    toast({ text: explainCode("coding_run_not_found") });
  else toast({ text: explain(error) });
}

/** The address of a thread that is in another session. */
async function otherOfThread(
  id: string,
  session: string,
): Promise<string | undefined> {
  const { value } = await call("thread.get", { id });
  return value.session_id === session
    ? undefined
    : placeOf.thread(value.session_id, id);
}

/**
 * Where a program of a project is. Without a tab it gets one in the session that
 * was used last.
 */
export async function addressOfProgram(
  kind: "terminal" | "coding_run",
  ref: string,
  project: string,
): Promise<string> {
  const { place } = await call("work_layout.find", { kind, ref });
  if (place === "home") return addressOf(TERMINALS);
  if (place !== null)
    return "new" in place
      ? placeOf.newIn(place.new)
      : addressOfTab(place.session, { kind, ref });
  const last = await lastSessionOf(project);
  return last === undefined
    ? placeOf.project(project)
    : addressOfTab(last, { kind, ref });
}

/**
 * Take the user to a tab of a session, with the keyboard in it. One that was
 * closed is opened again.
 */
export function goToTab(
  session: string,
  tab: { kind: TabKind; ref: string },
): void {
  const address = addressOfTab(session, tab);
  // Nothing follows an address that is there already.
  if (location.hash === address) turnToTab(areaOf({ session }), tab);
  else goTo(tab.kind === "session" ? placeOf.thread(session) : address);
}

/**
 * The same for a terminal or a coding run, wherever its tab is. Finding that out
 * takes a moment, and the user can go on meanwhile. So this resolves to what
 * takes them there. `project` is null for one in the home folder. `beside` is what
 * the drawer shows then, where there is one.
 */
export async function wayToProgram(
  kind: "terminal" | "coding_run",
  ref: string,
  project: string | null,
  beside?: DrawerPart,
): Promise<() => void> {
  const tab = { kind, ref };
  const wayIn = (session: string) => () => {
    const go = () => goToTab(session, tab);
    if (beside === undefined) go();
    else showInDrawer(session, beside, go);
  };
  const { place: found } = await call("work_layout.find", tab);
  if (typeof found === "object" && found !== null && "session" in found)
    return wayIn(found.session);
  const last =
    found === null && project !== null
      ? await lastSessionOf(project)
      : undefined;
  if (last !== undefined) return wayIn(last);
  // The address of a session that is still to begin says nothing of tabs, and
  // that of the home folder neither. So this one comes to the front before it is
  // shown. One without a tab gets it there: nothing else could show it.
  const place = found ?? (project === null ? "home" : { new: project });
  const area = areaOf(place);
  await area.ask(() => call("work_layout.get", { place }));
  return () => {
    const { layout } = area.state();
    if (layout && tabFor(layout, tab)) turnToTab(area, tab);
    else void openTab(kind, ref, "pane_in_use", { area }).catch(say);
    goTo(place === "home" ? addressOf(TERMINALS) : placeOf.newIn(place.new));
  };
}

function turnToTab(area: Area, thing: { kind: TabKind; ref: string }): void {
  const { layout } = area.state();
  const tab = layout && tabFor(layout, thing);
  if (tab) void area.goTo(tab.id, true).catch(say);
}

/** The address of a program that has its tab somewhere else. */
async function otherOfProgram(
  kind: "terminal" | "coding_run",
  ref: string,
  session: string,
): Promise<string | undefined> {
  const { place } = await call("work_layout.find", { kind, ref });
  if (place === null) return undefined;
  if (place === "home") return addressOf(TERMINALS);
  if ("new" in place) return placeOf.newIn(place.new);
  return place.session === session
    ? undefined
    : addressOfTab(place.session, { kind, ref });
}
