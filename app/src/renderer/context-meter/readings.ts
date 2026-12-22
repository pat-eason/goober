// What the engine says about how full the agents of one line of talk are. It is
// asked only while somebody looks at that line, and only after something happened
// that an agent reads. What the user types is nothing that has happened yet.

import type { ContextReading, Event } from "@goober/protocol";
import type { Delivery } from "../../preload/api.ts";
import { type Line, lineOf } from "../chat/data/conversation.ts";

/** Several events come at once. */
const TOGETHER = 150;

/** With a line in their data. They change that one and no other. */
const OF_A_LINE = new Set(["burst", "message", "turn"]);
/** Any of these can change what everybody reads, or how much they can. */
const OF_ALL = new Set([
  "agent",
  "litellm",
  "price",
  "profile",
  "project",
  "session",
  "thread",
]);

/**
 * Which line can have other numbers after this event. `all` for every one, and
 * undefined for none.
 */
export function changedBy({ kind, data }: Event): Line | "all" | undefined {
  // Every two seconds of a reply, and nobody is sent half of one.
  if (kind === "message.part_saved") return undefined;
  // It can have been in what a thread begins with.
  if (kind === "message.purged") return "all";
  const [of = ""] = kind.split(".");
  if (OF_ALL.has(of)) return "all";
  return OF_A_LINE.has(of) ? lineOf(data) : undefined;
}

export type Known = readonly ContextReading[] | undefined;

/** One line. What it was told last stays until there is something newer. */
export class Readings {
  readonly line: Line;
  readonly #ask: (line: Line) => Promise<Known>;
  readonly #listeners = new Set<() => void>();
  #known: Known;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #asking = false;
  #again = false;

  constructor(line: Line, ask: (line: Line) => Promise<Known>) {
    this.line = line;
    this.#ask = ask;
  }

  readonly known = (): Known => this.#known;

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    if (this.#listeners.size === 1) void this.#read();
    return () => {
      this.#listeners.delete(changed);
      if (this.isWatched) return;
      clearTimeout(this.#timer);
      this.#timer = undefined;
    };
  };

  get isWatched(): boolean {
    return this.#listeners.size > 0;
  }

  /** Something has happened. Without anybody who looks, this does nothing. */
  changed(): void {
    if (!this.isWatched) return;
    this.#timer ??= setTimeout(() => {
      this.#timer = undefined;
      void this.#read();
    }, TOGETHER);
  }

  /** One question at a time, and one more if something happened meanwhile. */
  async #read(): Promise<void> {
    if (this.#asking) {
      this.#again = true;
      return;
    }
    this.#asking = true;
    do {
      this.#again = false;
      try {
        this.#put(await this.#ask(this.line));
      } catch {
        // There is no engine right now, or the line is gone. The screen says so
        // elsewhere, and the next event or connection asks again.
      }
    } while (this.#again && this.isWatched);
    this.#asking = false;
  }

  #put(next: Known): void {
    // Most events change what one agent reads. The others are not drawn again.
    const before = new Map(this.#known?.map((each) => [each.agent_id, each]));
    this.#known = next?.map((each) => {
      const old = before.get(each.agent_id);
      return old && JSON.stringify(old) === JSON.stringify(each) ? old : each;
    });
    for (const listener of [...this.#listeners]) listener();
  }
}

/** Those that somebody looks at, and a few that they may come back to. */
export class AllReadings {
  /** The one used last is the last. */
  readonly #lines = new Map<string, Readings>();
  readonly #ask: (line: Line) => Promise<Known>;
  readonly #kept: number;

  constructor(ask: (line: Line) => Promise<Known>, kept: number) {
    this.#ask = ask;
    this.#kept = kept;
  }

  of(line: Line): Readings {
    const key = `${line.session}/${line.thread ?? ""}`;
    const known = this.#lines.get(key) ?? new Readings(line, this.#ask);
    this.#lines.delete(key);
    this.#lines.set(key, known);
    const idle = [...this.#lines].filter(([, each]) => !each.isWatched);
    for (const [old] of idle.slice(0, -this.#kept)) this.#lines.delete(old);
    return known;
  }

  receive(message: Delivery): void {
    if (message.push === "subscribed") this.#changed("all");
    else if (message.push === "event") this.#changed(changedBy(message));
  }

  #changed(which: Line | "all" | undefined): void {
    if (which === undefined) return;
    for (const each of this.#lines.values()) {
      const { session, thread } = each.line;
      const isIt =
        which === "all" ||
        (which.session === session && which.thread === thread);
      if (isIt) each.changed();
    }
  }
}
