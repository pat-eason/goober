// What is known of a folder while the drawer or the tab of a file shows something
// of it. All of it is in memory, and goes a moment after the last of them has
// closed or shows another folder. So when it opens again, nothing in it is from
// before.

import type { CompareWith, FileList } from "@goober/protocol";
import { useLayoutEffect, useMemo, useSyncExternalStore } from "react";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import {
  type ChangesSeen,
  isOpen,
  lookAtChanges,
  lookAtMarks,
} from "./changes.ts";
import { BACK, Look, type Seen, Turns } from "./look.ts";
import { FolderWatch } from "./watching.ts";

/** From one session to the next the same folder can stay on display. */
const LINGERS_MS = 1_000;
/** Lists of files at once. A tree can have many folders open. */
const LISTS = 4;

/**
 * The system can lose a change or tell it very late, mostly while a lot is built
 * somewhere. So whatever is on display is asked for again after this long, and
 * soon after the user comes back to the window.
 */
const SURE_MS = 20_000;
const SOON_MS = 1_000;
/** How often somebody looks whether it is time for that. */
const TICK_MS = 5_000;

type CanBeOld = Pick<Look<unknown>, "refresh" | "makeSure">;

export class OpenFolder {
  readonly id: string;
  readonly watch: FolderWatch;
  readonly #changes = new Map<CompareWith, Look<ChangesSeen>>();
  readonly #lists = new Map<string, Look<FileList>>();
  readonly #others = new Set<CanBeOld>();
  readonly #turns = new Turns(LISTS);

  constructor(id: string) {
    this.id = id;
    const params = { workspace_id: id };
    const engine = {
      watch: () => call("files.watch", params),
      unwatch: () => call("files.unwatch", params),
    };
    this.watch = new FolderWatch(id, engine, {
      changed: () => this.refresh(),
      viewed: () => {
        for (const look of this.#changes.values()) look.refresh("part");
      },
    });
  }

  changes(compare: CompareWith): Look<ChangesSeen> {
    const look =
      this.#changes.get(compare) ??
      new Look(
        () => lookAtChanges(this.id, compare),
        isOpen,
        (seen) => lookAtMarks(this.id, seen),
      );
    this.#changes.set(compare, look);
    return look;
  }

  /** What is in one folder of it. The top has no name. */
  list(folder: string, show_ignored: boolean): Look<FileList> {
    const key = `${show_ignored} ${folder}`;
    const params = { workspace_id: this.id, folder, show_ignored };
    const look =
      this.#lists.get(key) ??
      new Look(
        () => this.#turns.take(() => call("files.list", params)),
        ({ marks }) => marks === "unknown",
      );
    this.#lists.set(key, look);
    return look;
  }

  /** The same for a question of somebody else, for as long as they have it. */
  follow(look: CanBeOld): () => void {
    this.#others.add(look);
    return () => this.#others.delete(look);
  }

  refresh(): void {
    for (const look of this.#looks()) look.refresh();
  }

  makeSure(age: number, rarely?: number): void {
    for (const look of this.#looks()) look.makeSure(age, rarely);
  }

  *#looks(): Iterable<CanBeOld> {
    yield* this.#changes.values();
    yield* this.#lists.values();
    yield* this.#others;
  }
}

interface Held {
  folder: OpenFolder;
  holders: number;
  timer: ReturnType<typeof setTimeout> | undefined;
  unlisten: () => void;
}

const all = new Map<string, Held>();
/** The engine watches few folders at once, so the last one goes first. */
const leaving = new Set<Promise<void>>();

/**
 * Only for a window that somebody can see. It can be beside the one that they
 * work in, or on another screen.
 */
function makeSure(age: number, rarely?: number): void {
  if (document.visibilityState !== "visible") return;
  for (const { folder, holders } of all.values())
    if (holders > 0) folder.makeSure(age, rarely);
}
for (const [target, back] of [
  [window, "focus"],
  [document, "visibilitychange"],
] as const)
  target.addEventListener(back, () => makeSure(SOON_MS, BACK));
let ticking: ReturnType<typeof setInterval> | undefined;

function letGo(held: Held): void {
  clearTimeout(held.timer);
  all.delete(held.folder.id);
  held.unlisten();
  if (all.size === 0) {
    clearInterval(ticking);
    ticking = undefined;
  }
  const left = held.folder.watch.stop();
  leaving.add(left);
  void left.then(() => leaving.delete(left));
}

function find(id: string): Held {
  const there = all.get(id);
  if (there) return there;
  const folder = new OpenFolder(id);
  const held: Held = {
    folder,
    holders: 0,
    timer: undefined,
    unlisten: listen((message) => folder.watch.receive(message)),
  };
  all.set(id, held);
  ticking ??= setInterval(() => makeSure(SURE_MS), TICK_MS);
  return held;
}

function hold(id: string): () => void {
  const held = find(id);
  held.holders++;
  clearTimeout(held.timer);
  // Nobody comes back to those while this one is on display.
  for (const other of [...all.values()])
    if (other !== held && other.holders === 0) letGo(other);
  void Promise.all(leaving).then(() => {
    if (held.holders > 0) held.folder.watch.start();
  });
  return () => {
    held.holders--;
    if (held.holders > 0) return;
    clearTimeout(held.timer);
    held.timer = setTimeout(() => letGo(held), LINGERS_MS);
  };
}

/** The folder with this id, which stays on display with whoever calls this. */
export function useOpenFolder(id: string): OpenFolder {
  const folder = useMemo(() => find(id).folder, [id]);
  // Before anything else happens, so that it is still the same one.
  useLayoutEffect(() => hold(id), [id]);
  return folder;
}

export const useLook = <T>({ watch, seen }: Look<T>): Seen<T> =>
  useSyncExternalStore(watch, seen, seen);

/** The same for as many as there are. `looks` stays the same until they change. */
export function useLooks<T>(looks: readonly Look<T>[]): readonly Seen<T>[] {
  const [watch, read] = useMemo(() => {
    let last: readonly Seen<T>[] = [];
    return [
      (changed: () => void) => {
        const all = looks.map((look) => look.watch(changed));
        return () => {
          for (const leave of all) leave();
        };
      },
      () => {
        const now = looks.map((look) => look.seen());
        const isSame =
          now.length === last.length && now.every((it, at) => it === last[at]);
        if (!isSame) last = now;
        return last;
      },
    ] as const;
  }, [looks]);
  return useSyncExternalStore(watch, read, read);
}

export const useIsLate = ({ watch }: OpenFolder): boolean =>
  useSyncExternalStore(watch.listen, watch.isLate, watch.isLate);
