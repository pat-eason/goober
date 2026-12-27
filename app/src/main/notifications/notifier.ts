// Tells the user that something waits while they are in another app, and has the
// number on the Dock. In front of Goober nothing comes: its window says the same.

import { type Method, type Outcome, SETTINGS } from "@goober/protocol";
import { News, SWITCHES, switchOf, type Words, wordsFor } from "./notices.ts";
import type { AllWaiting, Waiting } from "./watch.ts";

/** From one notification to the next. What comes meanwhile is in one together. */
export const TOGETHER_MS = 5_000;

/** The Mac, or what stands in for it. */
export interface Desktop {
  isInFront(): boolean;
  /** The number on the Dock, and in the name of the window. */
  count(open: number): void;
  show(
    words: Words & { silent: boolean },
    on: { click(): void; fail(reason: string): void },
  ): { close(): void };
}

export interface NotifierOptions {
  desktop: Desktop;
  invoke: (method: Method, params: object) => Promise<Outcome>;
  /** Bring the window to the front, at this item. */
  goTo: (id: string) => void;
  /** Said once for each start of the app, because the next one fails as well. */
  failed: () => void;
  log: (line: string) => void;
}

interface Shown {
  ids: readonly string[];
  notification: { close(): void };
}

export class Notifier {
  readonly #options: NotifierOptions;
  readonly #news = new News();
  #now: AllWaiting = { open: 0, items: [] };
  /** Those that nobody was told about yet. */
  #waiting = new Set<string>();
  #pause: ReturnType<typeof setTimeout> | undefined;
  #isTelling = false;
  #shown: Shown[] = [];
  #hasFailed = false;

  constructor(options: NotifierOptions) {
    this.#options = options;
  }

  take(all: AllWaiting): void {
    const { desktop } = this.#options;
    this.#now = all;
    desktop.count(all.open);
    const there = new Set(all.items.map(({ id }) => id));
    this.#withdraw((ids) => !ids.some((id) => there.has(id)));
    // What comes while the user looks at Goober is no news a moment later.
    const news = this.#news.take(all);
    if (desktop.isInFront()) return;
    for (const { id } of news) this.#waiting.add(id);
    if (this.#pause === undefined) void this.#tell();
  }

  /** The user is at Goober now, and sees there what waits. */
  inFront(): void {
    this.#waiting.clear();
    this.#withdraw(() => true);
  }

  #withdraw(isOver: (ids: readonly string[]) => boolean): void {
    const over = this.#shown.filter(({ ids }) => isOver(ids));
    this.#shown = this.#shown.filter((each) => !over.includes(each));
    for (const { notification } of over) notification.close();
  }

  async #tell(): Promise<void> {
    if (this.#isTelling || this.#waiting.size === 0) return;
    this.#isTelling = true;
    const settings = await this.#settings();
    this.#isTelling = false;
    // Without an engine. It is asked for the list again once it is back.
    if (settings === undefined) return;
    // Only what still waits, and as it is now.
    const items = this.#now.items.filter(
      ({ id, kind }) => this.#waiting.has(id) && settings[switchOf(kind)],
    );
    this.#waiting.clear();
    if (items.length === 0 || this.#options.desktop.isInFront()) return;
    this.#show(items, !settings["notify.sound"]);
    this.#pause = setTimeout(() => {
      this.#pause = undefined;
      void this.#tell();
    }, TOGETHER_MS);
  }

  #show(items: readonly Waiting[], silent: boolean): void {
    const { desktop, goTo, failed, log } = this.#options;
    const ids = items.map(({ id }) => id);
    // The same run asks something else, and this one is about that.
    this.#withdraw((before) => before.every((id) => ids.includes(id)));
    const notification = desktop.show(
      { ...wordsFor(items), silent },
      {
        click: () => {
          // The first that still waits. Otherwise the window says that it is over.
          const there = this.#now.items.find(({ id }) => ids.includes(id));
          goTo(there?.id ?? (ids[0] as string));
        },
        fail: (reason) => {
          log(`macOS did not show a notification: ${reason}`);
          if (this.#hasFailed) return;
          this.#hasFailed = true;
          failed();
        },
      },
    );
    this.#shown.push({ ids, notification });
  }

  async #settings(): Promise<Record<string, boolean> | undefined> {
    const keys = [...SWITCHES, "notify.sound"] as const;
    const outcome = await this.#options.invoke("settings.get", { keys });
    if ("error" in outcome) return undefined;
    const { value: found } = outcome.result as {
      value: Record<string, unknown>;
    };
    return Object.fromEntries(
      keys.map((key) => {
        const { default: usual } = SETTINGS[key] as { default: unknown };
        return [key, (found[key] ?? usual) === true];
      }),
    );
  }
}
