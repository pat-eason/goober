// What waits for the user, for the main process: it has to know that when no
// window is open, too. It keeps the numbers, the kinds and the names of the
// project and the session. A question, a command or a path is in the same answer
// of the engine, and none of them leaves this file.

import type { Inbox, InboxItem, InboxKind, Versioned } from "@goober/protocol";
import type { Delivery } from "../../preload/api.ts";
import { withName } from "../../renderer/tools/names.ts";
import type { Link } from "../engine/link.ts";
import type { Outlet } from "../engine/outlet.ts";

export interface Waiting {
  id: string;
  version: string;
  kind: InboxKind;
  /** In Goober's words, with the name of the coding tool that it is about. */
  title: string;
  project: string | null;
  session: string | null;
}

export interface AllWaiting {
  /** All of them, also those that are not in `items` because there are too many. */
  open: number;
  /** In the engine's order. */
  items: readonly Waiting[];
}

/** The same as in the window: docs/PROTOCOL.md, "When to ask again". */
const ABOUT = [
  "burst",
  "coding_run",
  "workspace",
  "project",
  "session",
  "task",
  "decision",
  "repository",
  "thread",
  "agent",
];
const LIVE = ["coding_run.question", "inbox.changed"];

const TOGETHER_MS = 200;
/** The clocks of the engine and of the app can differ by a little. */
const A_LITTLE_LATER_MS = 250;
/** `setTimeout` takes no more. */
const LONGEST_MS = 2 ** 31 - 1;

type Engine = Pick<Link, "invoke" | "subscribe" | "onStatus" | "status">;

export class WaitingWatch {
  readonly #engine: Engine;
  readonly #tell: (all: AllWaiting) => void;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #isAsking = false;
  /** Something came while it was asking. */
  #isBehind = false;
  /** The events come from somewhere already. */
  #follows = false;

  constructor(engine: Engine, tell: (all: AllWaiting) => void) {
    this.#engine = engine;
    this.#tell = tell;
  }

  start(): void {
    this.#engine.onStatus(({ state }) => {
      if (state === "connected") this.#soon(0);
    });
    if (this.#engine.status.state === "connected") this.#soon(0);
  }

  #soon(pause: number): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(
      () => void this.#ask(),
      Math.min(Math.max(pause, 0), LONGEST_MS),
    );
  }

  async #ask(): Promise<void> {
    if (this.#isAsking) {
      this.#isBehind = true;
      return;
    }
    this.#isAsking = true;
    this.#isBehind = false;
    const outcome = await this.#engine.invoke("inbox.items", {});
    this.#isAsking = false;
    // Without an engine nothing is known, and it says when it is back.
    if ("error" in outcome) return;
    const { seq, value } = outcome.result as Versioned<Inbox>;
    if (!this.#follows) this.#follow(seq);
    this.#tell({ open: value.count.open, items: value.items.map(named) });
    if (this.#isBehind) this.#soon(TOGETHER_MS);
    else {
      const next = nextEnd(value.items);
      if (next !== undefined) this.#soon(next - Date.now() + A_LITTLE_LATER_MS);
    }
  }

  #follow(seq: number): void {
    this.#follows = true;
    let dealtWith: (count: unknown) => void = () => {};
    const outlet: Outlet = {
      post: (message) => {
        const delivery = message as Delivery;
        // The end of this one. The next answer says where to go on.
        if (delivery.push === "resync_required") {
          this.#follows = false;
          this.#soon(TOGETHER_MS);
        } else if (canChange(delivery)) this.#soon(TOGETHER_MS);
        // Not while it is being posted, because it counts this one after that.
        queueMicrotask(() => dealtWith(1));
      },
      onMessage: (handler) => {
        dealtWith = handler;
      },
      onClose: () => {},
      close: () => {},
    };
    this.#engine.subscribe(seq, outlet);
  }
}

function canChange(message: Delivery): boolean {
  if (message.push === "live") return LIVE.includes(message.kind);
  if (message.push !== "event") return false;
  return (
    ABOUT.includes(message.entity_type) || message.kind === "setting.changed"
  );
}

const named = ({
  id,
  version,
  kind,
  title,
  names,
  about,
}: InboxItem): Waiting => ({
  id,
  version,
  kind,
  title: withName(title, about.tool),
  project: names.project,
  session: names.session,
});

/** Time makes no event. A request ends by itself, and a day does. */
function nextEnd(items: readonly InboxItem[]): number | undefined {
  const ends = items.flatMap(({ kind, detail }) => {
    if ("request" in detail) return [detail.request.expires_at];
    if (kind !== "day_limit" && kind !== "burst_day_limit") return [];
    const now = new Date();
    const [year, month] = [now.getFullYear(), now.getMonth()];
    return [new Date(year, month, now.getDate() + 1).getTime()];
  });
  return ends.length === 0 ? undefined : Math.min(...ends);
}
