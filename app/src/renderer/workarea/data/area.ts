// One arrangement of tabs, as this window has it. The engine keeps it, and every
// window shows the same. This knows nothing of the page.
//
// - A change shows at once, and then the engine is told. Changes go one after
//   the other, each made from what the last one left behind.
// - Another window can have been faster. Then the engine refuses, and what it
//   has now is shown. Opening, closing and bringing a tab to the front are done
//   again on top of that, because they fit whatever arrangement there is. The
//   others are not: whoever moved a tab saw another picture.
// - The drawer beside the tabs is kept with them and goes the same way. What is
//   done to it is done again as well.
// - Without a connection nothing is lost. What was not answered is compared with
//   what the engine has once it is back.
//
// Which pane is in use, which tabs were used last and what fills the area is of
// this window alone, and is not kept.

import type {
  Drawer,
  LayoutFile,
  LayoutNode,
  LayoutStack,
  LayoutTab,
  Place,
  WorkLayout,
} from "@goober/protocol";
import { EngineError } from "../../shell/engine.ts";
import type { Refused } from "../layout/plan-drop.ts";
import {
  showTab,
  stackOf,
  stacksOf,
  stackWith,
  tabsOf,
  thingOf,
  topStack,
} from "../layout/tree.ts";

/** The same place always has the same one. */
export const placeKey = (place: Place): string => {
  if (place === "home") return "home";
  return "new" in place ? `new/${place.new}` : `session/${place.session}`;
};

export interface LayoutEngine {
  get(place: Place): Promise<WorkLayout>;
  /** Without a `drawer`, that one stays as it is. */
  set(
    place: Place,
    layout: LayoutNode,
    base: number,
    drawer?: Drawer,
  ): Promise<WorkLayout>;
}

/** Undefined when there is nothing to change any more. */
export type Apply = (now: LayoutNode) => LayoutNode | Refused | undefined;

export interface AreaState {
  /** Undefined until the engine has said it. */
  layout: LayoutNode | undefined;
  /** Null where there is none, and undefined until the engine has said it. */
  drawer: Drawer | null | undefined;
  /** The files that the tabs and the drawer have an id of. */
  files: readonly LayoutFile[];
  /** Why it could not be asked for, by its code. */
  problem: string | undefined;
  /** The id of the pane that new tabs go to. It is always one that is there. */
  inUse: string;
  /** Ids of tabs, the one that was in use last first. */
  used: readonly string[];
  /** The pane that fills the area, if one does. */
  filled: string | undefined;
  /** Only the pane in use is shown, with the tabs of all of them. */
  isNarrow: boolean;
  /**
   * How often the user has turned to each thing: see `thingOf`. When this grows,
   * the keyboard goes there.
   */
  turned: Readonly<Record<string, number>>;
  /**
   * How often the user has gone to a tab. Everything else that puts another one
   * in front leaves it as it is.
   */
  turns: number;
}

/** What the engine would have said, by its code. It explains itself the same. */
export class LayoutRefused extends EngineError {
  constructor(code: string) {
    super(code, code);
  }
}

/** For what is no change of the layout by itself, such as `work_layout.take`. */
type Run = (now: WorkLayout) => Promise<WorkLayout>;

interface Pending {
  apply: Apply;
  /** Given for a change of the drawer, which leaves the layout as it is. */
  drawer?: ((now: Drawer) => Drawer) | undefined;
  run: Run | undefined;
  again: boolean;
  /** How often somebody else was faster. */
  tries: number;
  done: () => void;
  failed: (error: unknown) => void;
}

const MOST_TRIES = 20;

const codeOf = (error: unknown): string =>
  (error as { code?: string }).code ?? "internal";

/** Nobody knows whether the engine has done it. */
const UNANSWERED: ReadonlySet<string> = new Set([
  "not_connected",
  "connection_lost",
]);

export class Area {
  readonly place: Place;
  readonly #engine: LayoutEngine;
  readonly #listeners = new Set<() => void>();
  /** What the engine said last. */
  #known: WorkLayout | undefined;
  readonly #pending: Pending[] = [];
  /** What the first of them was sent as, when the connection went. */
  #unanswered: LayoutNode | undefined;
  #busy = false;
  /** What is known can be old, and has to be asked for. */
  #isOld = true;
  /** The version that the engine spoke of last. */
  #heard: number | undefined;
  #state: AreaState = {
    layout: undefined,
    drawer: undefined,
    files: [],
    problem: undefined,
    inUse: "",
    used: [],
    filled: undefined,
    isNarrow: false,
    turned: {},
    turns: 0,
  };
  /** More than 0 while several changes are one for whoever listens. */
  #together = 0;
  #isUntold = false;

  constructor(place: Place, engine: LayoutEngine) {
    this.place = place;
    this.#engine = engine;
  }

  readonly state = (): AreaState => this.#state;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** What is changed in `run` is told as one, once all of it is done. */
  together<T>(run: () => T): T {
    this.#together += 1;
    try {
      return run();
    } finally {
      this.#together -= 1;
      if (this.#together === 0 && this.#isUntold) this.#tellAll();
    }
  }

  /** Ask again how it is now. Also once there is a connection. */
  refresh(): void {
    this.#isOld = true;
    void this.#work();
  }

  /**
   * The engine says that there is a version, which can be the one that comes of
   * what this window has just sent. Where nobody looks it is asked for once
   * somebody does: see `refresh`.
   */
  heard(version: number): void {
    this.#heard = version;
    if (this.#listeners.size > 0) void this.#work();
  }

  /**
   * Show the change and have it stored. Resolves once it is, and rejects when it
   * was not. `again` is for one that still makes sense when somebody else has
   * changed something: see above.
   */
  change(apply: Apply, { again = false } = {}): Promise<void> {
    const now = this.#state.layout;
    if (now !== undefined) {
      const next = apply(now);
      if (next === undefined || next === now) return Promise.resolve();
      if ("refused" in next)
        return Promise.reject(new LayoutRefused(next.refused));
    }
    return this.#queue({ apply, run: undefined, again });
  }

  /**
   * The same for the drawer. It fits whatever another window has done, so it is
   * always done again. Where there is no drawer nothing happens.
   */
  changeDrawer(change: Partial<Drawer>): Promise<void> {
    const { drawer } = this.#state;
    if (drawer === null) return Promise.resolve();
    const apply = (now: Drawer) => ({ ...now, ...change });
    if (drawer !== undefined && isSameDrawer(apply(drawer), drawer))
      return Promise.resolve();
    return this.#queue({
      apply: (now) => now,
      drawer: apply,
      run: undefined,
      again: true,
    });
  }

  /** Have the engine change it. It shows once that is done. */
  ask(run: Run): Promise<void> {
    return this.#queue({ apply: (now) => now, run, again: true });
  }

  #queue(change: Omit<Pending, "tries" | "done" | "failed">): Promise<void> {
    return new Promise((done, failed) => {
      this.#pending.push({ ...change, tries: 0, done, failed });
      this.#show();
      void this.#work();
    });
  }

  // Of this window ----------------------------------------------------------------

  /** The user is in this pane, and with its front tab. */
  use(stack: string): void {
    const { layout, inUse, used } = this.#state;
    const front = layout && stackOf(layout, stack)?.active;
    if (!front || (inUse === stack && used[0] === front)) return;
    this.#set({ inUse: stack, used: lastUsed(used, front) });
  }

  /** Let the pane in use fill the area, or show all of them again. */
  fill(on: boolean): void {
    this.#set({ filled: on ? this.#state.inUse : undefined });
  }

  /** Take the keyboard to what is in this tab. */
  turnTo(tab: Pick<LayoutTab, "kind" | "ref">): void {
    const thing = thingOf(tab);
    const { turned } = this.#state;
    this.#set({ turned: { ...turned, [thing]: (turned[thing] ?? 0) + 1 } });
  }

  /**
   * Bring a tab to the front, wherever it is, and take the user to its pane.
   * Only for what the user does. Resolves once that is stored.
   */
  goTo(id: string, keyboard: boolean): Promise<void> {
    const { layout, turns } = this.#state;
    const stack = layout && stackWith(layout, id);
    const tab = stack?.tabs.find((tab) => tab.id === id);
    if (stack === undefined || tab === undefined) return Promise.resolve();
    return this.together(() => {
      const stored = this.change((now) => showTab(now, id), { again: true });
      this.use(stack.id);
      if (keyboard) this.turnTo(tab);
      this.#set({ turns: turns + 1 });
      return stored;
    });
  }

  /** There is room for one pane only. The arrangement stays as it is. */
  setNarrow(isNarrow: boolean): void {
    if (isNarrow !== this.#state.isNarrow) this.#set({ isNarrow });
  }

  // With the engine -------------------------------------------------------------------

  get #hasToAsk(): boolean {
    const { version } = this.#known ?? {};
    return this.#isOld || (this.#heard ?? version) !== version;
  }

  async #work(): Promise<void> {
    if (this.#busy) return;
    this.#busy = true;
    try {
      for (;;) {
        if (this.#hasToAsk) {
          if (!(await this.#ask())) return;
        } else if (this.#pending.length > 0) {
          if (!(await this.#tell())) return;
        } else return;
      }
    } finally {
      this.#busy = false;
    }
  }

  /** False when it has to wait for a connection, or for good. */
  async #ask(): Promise<boolean> {
    this.#isOld = false;
    this.#heard = undefined;
    let now: WorkLayout;
    try {
      now = await this.#engine.get(this.place);
    } catch (error) {
      this.#isOld = true;
      const code = codeOf(error);
      this.#set({ problem: code });
      if (!UNANSWERED.has(code))
        for (const { failed } of this.#pending.splice(0)) failed(error);
      return false;
    }
    const before = this.#known;
    const sent = this.#unanswered;
    this.#known = now;
    this.#unanswered = undefined;
    if (sent !== undefined && isSame(sent, now.layout))
      this.#pending.shift()?.done();
    else if (before !== undefined && before.version !== now.version)
      this.#giveUp();
    this.#show();
    return true;
  }

  /** What was meant for another picture is not done. */
  #giveUp(): void {
    const all = this.#pending.splice(0);
    const isKept = (each: Pending) => each.again && each.tries < MOST_TRIES;
    this.#pending.push(...all.filter(isKept));
    for (const each of all)
      if (!isKept(each)) each.failed(new LayoutRefused("layout_stale"));
  }

  /** The first change that is waiting. False when there is no connection. */
  async #tell(): Promise<boolean> {
    const known = this.#known as WorkLayout;
    const next = this.#pending[0] as Pending;
    const settle = (end: () => void): true => {
      this.#pending.shift();
      end();
      this.#show();
      return true;
    };
    const layout = next.apply(known.layout);
    const drawer = known.drawer ? next.drawer?.(known.drawer) : undefined;
    const isNew =
      (layout !== undefined && layout !== known.layout) ||
      (drawer !== undefined &&
        known.drawer !== null &&
        !isSameDrawer(drawer, known.drawer));
    if (!next.run && !isNew) return settle(next.done);
    if (layout !== undefined && "refused" in layout)
      return settle(() => next.failed(new LayoutRefused(layout.refused)));
    const wanted = layout ?? known.layout;
    try {
      this.#known = next.run
        ? await next.run(known)
        : await this.#engine.set(this.place, wanted, known.version, drawer);
    } catch (error) {
      const code = codeOf(error);
      const isLost = UNANSWERED.has(code);
      if (code === "layout_stale" && next.tries < MOST_TRIES) {
        next.tries += 1;
        this.#isOld = true;
        return true;
      }
      if (isLost) this.#isOld = true;
      // It can be sent again and mean the same, which a request to do something
      // cannot.
      if (isLost && next.drawer) {
        // It waits. If the engine has done it, there is nothing to do any more.
      } else if (isLost && !next.run) this.#unanswered = wanted;
      else settle(() => next.failed(error));
      return !isLost;
    }
    return settle(next.done);
  }

  // What is shown -----------------------------------------------------------------------

  #show(): void {
    if (this.#known === undefined) return;
    let { layout, drawer } = this.#known;
    const { files } = this.#known;
    for (const { apply, drawer: change } of this.#pending) {
      const next = apply(layout);
      if (next !== undefined && !("refused" in next)) layout = next;
      if (drawer !== null && change !== undefined) drawer = change(drawer);
    }
    // The same one while nothing is new, so that nobody draws it again.
    const { drawer: shown } = this.#state;
    if (shown && drawer && isSameDrawer(shown, drawer)) drawer = shown;
    this.#set({ layout, drawer, files, problem: undefined });
  }

  #set(change: Partial<AreaState>): void {
    const next = { ...this.#state, ...change };
    this.#state = next.layout === undefined ? next : settled(next, next.layout);
    if (this.#together > 0) this.#isUntold = true;
    else this.#tellAll();
  }

  #tellAll(): void {
    this.#isUntold = false;
    for (const listener of [...this.#listeners]) listener();
  }
}

/** The pane in use, the last tabs and the pane that fills are ones that are there. */
function settled(state: AreaState, layout: LayoutNode): AreaState {
  const tabs = new Set(tabsOf(layout).map(({ id }) => id));
  const used = state.used.filter((id) => tabs.has(id));
  const pane =
    stackOf(layout, state.inUse) ??
    stackWith(layout, used[0] ?? "") ??
    topStack(layout);
  return {
    ...state,
    inUse: pane.id,
    used: pane.active === null ? used : lastUsed(used, pane.active),
    filled:
      state.filled === pane.id && stacksOf(layout).length > 1
        ? pane.id
        : undefined,
  };
}

const lastUsed = (used: readonly string[], tab: string): readonly string[] =>
  used[0] === tab ? used : [tab, ...used.filter((id) => id !== tab)];

const isSameDrawer = (one: Drawer, other: Drawer): boolean =>
  one.open === other.open &&
  one.part === other.part &&
  one.width === other.width &&
  one.selection === other.selection &&
  one.compare === other.compare &&
  one.folder === other.folder;

/** Whether two layouts are the same. The order of their keys is not looked at. */
export function isSame(one: LayoutNode, other: LayoutNode): boolean {
  if ("stack" in one)
    return "stack" in other && stackText(one.stack) === stackText(other.stack);
  if ("stack" in other) return false;
  const [a, b] = [one.split, other.split];
  return (
    a.id === b.id &&
    a.direction === b.direction &&
    a.ratio === b.ratio &&
    isSame(a.a, b.a) &&
    isSame(a.b, b.b)
  );
}

const stackText = ({ id, active, tabs }: LayoutStack): string =>
  JSON.stringify([
    id,
    active,
    ...tabs.map(({ id, kind, ref, flags }) => [
      id,
      kind,
      ref,
      flags && [flags.folder, flags.preview, flags.view],
    ]),
  ]);
