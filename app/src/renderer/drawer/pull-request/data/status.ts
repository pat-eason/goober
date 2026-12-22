// What is known of the pull request of one folder, for as long as somebody can see
// something of it. The engine asks GitHub only while it is told that somebody does,
// so this tells it, and tells it again when that ends: when the drawer closes, when
// the window is hidden, when another folder is on display.
//
// An answer is as good as the moment it was given. After everything that can make it
// an old one it is in doubt, until the next one is there.

import type { PrChanged, PrRefreshed, PrStatus } from "@goober/protocol";
import type { Delivery } from "../../../../preload/api.ts";

/** From one session to the next the same folder can stay on display. */
const LINGERS_MS = 1_000;
/** After a change there can be more, and one answer is good for all of them. */
const TOGETHER_MS = 100;
/**
 * All folders together get a few questions in a minute, so the answer to a click can
 * take that long. After this nobody says any more that it is on its way.
 */
const LOOKS_AT_MOST_MS = 75_000;

/** Events about these can have changed what there is to ask, or whether to. */
const ABOUT = ["workspace", "worktree", "project"];

export interface PrEngine {
  status(): Promise<PrStatus>;
  watch(checks_shown: boolean): Promise<unknown>;
  unwatch(): Promise<unknown>;
  refresh(): Promise<PrRefreshed>;
}

export interface Known {
  /** Undefined until there is an answer. */
  status: PrStatus | undefined;
  /** Why there is no newer answer than that. Undefined when there is none. */
  problem: unknown;
  /** Something has happened since, and nobody has answered after it. */
  isDoubtful: boolean;
  /** The user has asked for a look, and it has not come back. */
  isLooking: boolean;
  /** They asked too early, and can again at this time. */
  freeAt: number | undefined;
}

const NOTHING: Known = {
  status: undefined,
  problem: undefined,
  isDoubtful: false,
  isLooking: false,
  freeAt: undefined,
};

/** Tries something again, less and less often. */
class Tries {
  /** Seconds between one and the next. The last one goes on. */
  static readonly #PAUSES = [1, 2, 4, 8, 16, 30];
  readonly #job: () => void;
  #failures = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(job: () => void) {
    this.#job = job;
  }

  failed(): void {
    const at = Math.min(this.#failures++, Tries.#PAUSES.length - 1);
    clearTimeout(this.#timer);
    this.#timer = setTimeout(this.#job, (Tries.#PAUSES[at] ?? 1) * 1_000);
  }

  worked(): void {
    this.#failures = 0;
    clearTimeout(this.#timer);
  }
}

export class PullRequestStatus {
  readonly #id: string;
  readonly #engine: PrEngine;
  readonly #listeners = new Set<() => void>();
  #known = NOTHING;

  /** Each that shows it, and whether that is the list of checks as well. */
  readonly #viewers = new Set<{ checks: boolean }>();
  #isShown = false;
  #leaving: ReturnType<typeof setTimeout> | undefined;
  #isVisible: boolean;
  /** The page follows the events. Before that the engine tells it nothing. */
  #isFollowing: boolean;

  #isAsking = false;
  /** There is a reason to ask. */
  #isOld = true;
  /** How often there was one to doubt what is known. */
  #doubts = 0;
  #soon: ReturnType<typeof setTimeout> | undefined;
  readonly #asking = new Tries(() => this.#ask());

  /**
   * What the engine heard last: whether the checks are on display, or `not` that
   * anything is. Undefined when it can be either.
   */
  #told: boolean | "not" | undefined = "not";
  /** What was told before this is worth nothing. */
  #era = 0;
  #isTelling = false;
  readonly #telling = new Tries(() => void this.#tell());

  #looking: ReturnType<typeof setTimeout> | undefined;

  constructor(
    id: string,
    engine: PrEngine,
    now: { isFollowing: boolean; isVisible: boolean },
  ) {
    this.#id = id;
    this.#engine = engine;
    this.#isFollowing = now.isFollowing;
    this.#isVisible = now.isVisible;
  }

  readonly known = (): Known => this.#known;
  readonly listen = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** Somebody shows it from now on. Gives back what ends that. */
  show(checks: boolean): () => void {
    const viewer = { checks };
    this.#viewers.add(viewer);
    clearTimeout(this.#leaving);
    this.#isShown = true;
    if (this.#isOld) this.#ask();
    void this.#tell();
    return () => {
      this.#viewers.delete(viewer);
      if (this.#viewers.size > 0) return void this.#tell();
      this.#leaving = setTimeout(() => {
        this.#isShown = false;
        // It has names in it that were written by others. Whoever comes back gets
        // them from the engine.
        clearTimeout(this.#looking);
        this.#isOld = true;
        this.#set(NOTHING);
        void this.#tell();
      }, LINGERS_MS);
    };
  }

  setVisible(isVisible: boolean): void {
    if (this.#isVisible === isVisible) return;
    this.#isVisible = isVisible;
    if (isVisible) this.askAgain();
    void this.#tell();
  }

  /** Time has passed that nobody saw pass: the user was away, or the Mac slept. */
  askAgain(): void {
    this.#doubts++;
    if (this.#known.status !== undefined) this.#set({ isDoubtful: true });
    this.#ask();
  }

  receive(message: Delivery): void {
    if (message.push === "resync_required") {
      this.#isFollowing = false;
      this.#forgetTold(undefined);
    } else if (message.push === "subscribed") {
      // This is another connection, which nobody has told anything.
      this.#isFollowing = true;
      this.#forgetTold("not");
      this.askAgain();
    } else if (message.push === "live") {
      if (message.kind !== "pr.changed") return;
      const { folder_id } = message.payload as Partial<PrChanged>;
      if (folder_id !== this.#id) return;
      this.#endLooking();
      this.#ask();
    } else if (ABOUT.includes(message.entity_type)) {
      // It can have been turned off and on again, and that ends a watch. For one
      // that goes on it changes nothing to be told of again.
      this.#forgetTold(undefined);
      this.#isOld = true;
      this.#soon ??= setTimeout(() => {
        this.#soon = undefined;
        this.#ask();
      }, TOGETHER_MS);
    }
  }

  /** The user wants to know now. */
  async lookAgain(): Promise<void> {
    if (this.#known.isLooking || this.#known.freeAt !== undefined) return;
    this.#set({ isLooking: true });
    clearTimeout(this.#looking);
    try {
      const { started, wait_ms } = await this.#engine.refresh();
      if (started) {
        this.#looking = setTimeout(() => this.#endLooking(), LOOKS_AT_MOST_MS);
        return;
      }
      this.#set({ isLooking: false, freeAt: Date.now() + wait_ms });
      const free = () => this.#set({ freeAt: undefined });
      this.#looking = setTimeout(free, wait_ms);
    } catch {
      // Nobody watches, although somebody looks. That comes first then, and it
      // begins with a look.
      this.#set({ isLooking: false });
      this.#forgetTold(undefined);
      this.askAgain();
    }
  }

  // What there is to know ------------------------------------------------------------

  #isSeen(): boolean {
    return this.#isShown && this.#isVisible;
  }

  #ask(): void {
    this.#isOld = true;
    if (!this.#isAsking && this.#isSeen()) void this.#askAll();
  }

  /** Until there is nothing new to ask for. */
  async #askAll(): Promise<void> {
    this.#isAsking = true;
    while (this.#isOld && this.#isSeen()) {
      this.#isOld = false;
      const doubts = this.#doubts;
      let next: Partial<Known>;
      try {
        const status = await this.#engine.status();
        next = { status, problem: undefined };
        // That has ended every watch.
        if (status.state === "off") this.#forgetTold("not");
        this.#asking.worked();
      } catch (problem) {
        next = { problem };
        this.#asking.failed();
      }
      // It can have been closed meanwhile.
      if (!this.#isShown) break;
      this.#set({ ...next, isDoubtful: doubts !== this.#doubts });
      void this.#tell();
    }
    this.#isAsking = false;
  }

  // What the engine is told ----------------------------------------------------------

  /** What it should have heard by now. */
  #wanted(): boolean | "not" {
    const { status } = this.#known;
    if (!this.#isSeen() || !this.#isFollowing) return "not";
    // Where it is off nobody may be asked, and this would be refused.
    if (status === undefined || status.state === "off") return "not";
    // Nobody has gone yet, or somebody comes in a moment.
    if (this.#viewers.size === 0 && this.#told !== undefined) return this.#told;
    const checks = [...this.#viewers].some((it) => it.checks);
    // There is nothing to ask GitHub about. Only whoever has opened it wants to
    // see when that changes.
    const isIdle = status.state === "problem" && status.asked === null;
    return isIdle && !checks ? "not" : checks;
  }

  #forgetTold(told: "not" | undefined): void {
    this.#era++;
    this.#told = told;
  }

  /** One thing after another, because the last one counts. */
  async #tell(): Promise<void> {
    if (this.#isTelling) return;
    this.#isTelling = true;
    try {
      for (;;) {
        const wanted = this.#wanted();
        if (wanted === this.#told) break;
        const era = this.#era;
        if (wanted === "not") {
          // Without a connection there is nothing to end.
          await this.#engine.unwatch().catch(() => {});
          if (era === this.#era) this.#told = "not";
          continue;
        }
        await this.#engine.watch(wanted);
        this.#telling.worked();
        if (era !== this.#era) continue;
        this.#told = wanted;
        // What was read between the last answer and this was told to nobody.
        this.#ask();
      }
    } catch {
      // It can have been turned off, or the folder is gone. The answer says so.
      this.#telling.failed();
      this.#ask();
    } finally {
      this.#isTelling = false;
    }
  }

  #endLooking(): void {
    if (!this.#known.isLooking) return;
    clearTimeout(this.#looking);
    this.#set({ isLooking: false });
  }

  #set(change: Partial<Known>): void {
    this.#known = { ...this.#known, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}
