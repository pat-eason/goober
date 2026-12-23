// Being told when something changes in a folder, for as long as it is on display.
//
// macOS can take its time to begin with it. That says nothing about the folder or
// the drive, and what was read stays as good as it was when it was read. So it is
// tried again, less and less often, and only after a while the user hears that
// what is shown doesn't follow the folder yet.

import type { FilesChanged } from "@goober/protocol";
import type { Delivery } from "../../../preload/api.ts";

/** Seconds between one try and the next. The last one goes on. */
const PAUSES = [1, 2, 4, 8, 16, 30];
/** Seconds in which nothing is said about it. */
const QUIET = 10;

export interface WatchEngine {
  watch(): Promise<unknown>;
  unwatch(): Promise<unknown>;
}

export interface WatchListener {
  /** What was read can be old. */
  changed(): void;
  /** A file was marked as viewed, or lost its mark, in any window. */
  viewed(): void;
}

/** Without a connection the whole app says so, and `subscribed` comes after it. */
const OFFLINE = ["not_connected", "connection_lost"];
const codeOf = (error: unknown): string | undefined =>
  (error as { code?: string } | undefined)?.code;

export class FolderWatch {
  readonly #id: string;
  readonly #engine: WatchEngine;
  readonly #tell: WatchListener;
  readonly #listeners = new Set<() => void>();
  #isRunning = false;
  #isLate = false;
  /** Of the try that counts. What an older one answers says nothing any more. */
  #try = 0;
  #failures = 0;
  #next: ReturnType<typeof setTimeout> | undefined;
  #late: ReturnType<typeof setTimeout> | undefined;

  constructor(id: string, engine: WatchEngine, tell: WatchListener) {
    this.#id = id;
    this.#engine = engine;
    this.#tell = tell;
  }

  /** It should follow the folder by now, and doesn't. */
  readonly isLate = (): boolean => this.#isLate;
  readonly listen = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  start(): void {
    if (this.#isRunning) return;
    this.#isRunning = true;
    this.#begin();
  }

  /** Resolves when the engine has let go of it. */
  async stop(): Promise<void> {
    if (!this.#isRunning) return;
    this.#isRunning = false;
    this.#try++;
    clearTimeout(this.#next);
    this.#setOn();
    // Without a connection there is nothing to end.
    await this.#engine.unwatch().catch(() => {});
  }

  tryNow(): void {
    if (this.#isRunning) void this.#ask();
  }

  receive(message: Delivery): void {
    if (!this.#isRunning) return;
    if (message.push === "subscribed") {
      // This is another connection, which nobody has told to watch, and what
      // happened before it is not known.
      this.#tell.changed();
      this.#begin();
    }
    if (message.push !== "live") return;
    const { workspace_id } = message.payload as Partial<FilesChanged>;
    if (workspace_id !== this.#id) return;
    if (message.kind === "files.changed") this.#tell.changed();
    if (message.kind === "files.viewed_changed") this.#tell.viewed();
    if (message.kind === "files.watch_ended") {
      // The folder is gone, or on its way. Looking at it says which.
      this.#tell.changed();
      this.#begin(1);
    }
  }

  /** With `failures` it waits before the first try. */
  #begin(failures = 0): void {
    this.#failures = failures;
    this.#setOn();
    this.#late = setTimeout(() => this.#setLate(true), QUIET * 1_000);
    if (failures === 0) void this.#ask();
    else this.#askLater();
  }

  #askLater(): void {
    this.#try++;
    clearTimeout(this.#next);
    const pause = PAUSES[Math.min(this.#failures, PAUSES.length) - 1] ?? 1;
    this.#next = setTimeout(() => void this.#ask(), pause * 1_000);
  }

  async #ask(): Promise<void> {
    clearTimeout(this.#next);
    const number = ++this.#try;
    try {
      await this.#engine.watch();
      if (number !== this.#try) return;
      this.#setOn();
      // What changed between the first look and this was told to nobody.
      this.#tell.changed();
    } catch (error) {
      if (number !== this.#try) return;
      if (OFFLINE.includes(codeOf(error) ?? "")) this.#setOn();
      this.#failures++;
      this.#askLater();
    }
  }

  /** There is nothing to say about it. */
  #setOn(): void {
    clearTimeout(this.#late);
    this.#setLate(false);
  }

  #setLate(isLate: boolean): void {
    if (this.#isLate === isLate) return;
    this.#isLate = isLate;
    for (const listener of [...this.#listeners]) listener();
  }
}
