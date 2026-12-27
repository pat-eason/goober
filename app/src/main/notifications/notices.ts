// Which of the things that wait are news, and what a notification says about them.
// Only Goober's own words and the names of a project and a session are in it,
// because macOS keeps notifications and shows them on a locked screen.

import type { InboxKind } from "@goober/protocol";
import type { AllWaiting, Waiting } from "./watch.ts";

export const SWITCHES = ["notify.need", "notify.done", "notify.limit"] as const;
export type Switch = (typeof SWITCHES)[number];

const SWITCH_OF: Record<InboxKind, Switch> = {
  run_asks: "notify.need",
  burst_asks: "notify.need",
  burst_held: "notify.need",
  setup_failed: "notify.need",
  folder_missing: "notify.need",
  decision_open: "notify.need",
  tasks_suggested: "notify.need",
  request: "notify.need",
  run_failed: "notify.need",
  run_cut_off: "notify.need",
  run_finished: "notify.done",
  burst_day_limit: "notify.limit",
  plan_used_up: "notify.limit",
  day_limit: "notify.limit",
};

/** A kind that a newer engine has is something that waits, whatever it is. */
export const switchOf = (kind: InboxKind): Switch =>
  SWITCH_OF[kind] ?? "notify.need";

/**
 * With another version these ask something else than before. For the others it is
 * the same thing, a little different.
 */
const ASKS_ANEW: readonly InboxKind[] = ["run_asks", "burst_asks", "request"];

/** Keeps in mind what was there, and says what has come since. */
export class News {
  #known: ReadonlyMap<string, string> | undefined;

  take({ items }: AllWaiting): Waiting[] {
    const known = this.#known;
    this.#known = new Map(items.map(({ id, version }) => [id, version]));
    // What waits when the app starts is on its first screen.
    if (known === undefined) return [];
    return items.filter(({ id, version, kind }) => {
      const before = known.get(id);
      return (
        before === undefined || (before !== version && ASKS_ANEW.includes(kind))
      );
    });
  }
}

export interface Words {
  title: string;
  body: string;
}

const LONGEST_NAME = 60;
const MOST_NAMES = 3;

const short = (name: string): string => {
  const letters = [...name.replace(/\s+/g, " ").trim()];
  return letters.length > LONGEST_NAME
    ? `${letters.slice(0, LONGEST_NAME - 1).join("")}…`
    : letters.join("");
};

/** What it says about these. There is at least one. */
export function wordsFor(items: readonly Waiting[]): Words {
  const [first] = items;
  if (first !== undefined && items.length === 1) {
    const { title, project, session } = first;
    const names = [project, session].flatMap((name) => name ?? []).map(short);
    // Often a project has the name of its only session.
    return { title, body: [...new Set(names)].join(", ") };
  }
  const projects = items.flatMap(({ project }) => project ?? []).map(short);
  const names = [...new Set(projects)];
  const more = names.length - MOST_NAMES;
  return {
    title: `${items.length} things wait for you`,
    body:
      more > 0
        ? `${names.slice(0, MOST_NAMES).join(", ")} and ${more} more`
        : names.join(", "),
  };
}
