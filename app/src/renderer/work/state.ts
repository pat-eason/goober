// What goes on in a project, as one mark, in a few words and with the way there:
// what waits for the user first, then what is at work, and then what is only open.

import type { CodingRun, InboxItem } from "@goober/protocol";
import { isQuiet } from "../inbox/state.tsx";
import { inProject } from "../inbox/words.ts";
import { runWords, sumWords, WORKS } from "../running/words.ts";
import { nameOf } from "../tools/names.ts";

/** Where it can be seen. */
export type Way =
  | { kind: "item" | "session"; id: string }
  | { kind: "terminal" | "coding_run"; id: string };

export interface WorkState {
  /**
   * - `waits`: amber, somebody waits for the user.
   * - `news`: a ring, there is something to look at.
   * - `works`: a dot.
   */
  mark: "waits" | "news" | "works" | undefined;
  words: string;
  way: Way;
  /** What the user wants to see first has the smallest one. */
  rank: number;
}

type Run = Pick<CodingRun, "id" | "tool" | "state" | "changed_at">;

export interface GoesOn {
  /** What waits there, in the order of the list on Home. */
  items: readonly InboxItem[];
  /** Coding tools whose program is there. */
  runs: readonly Run[];
  /** The session in which an agent is writing. */
  writing: string | undefined;
  /** Terminals that no coding tool has. */
  terminals: readonly string[];
}

export const NOTHING: GoesOn = {
  items: [],
  runs: [],
  writing: undefined,
  terminals: [],
};

/** Nothing goes on. */
export const QUIET_RANK = 4;

const small = (words: string): string =>
  words.charAt(0).toLowerCase() + words.slice(1);

/** "Claude Code: at work, 6 min". */
const ofRun = (run: Run, now: number): string =>
  `${nameOf(run.tool)}: ${small(runWords(run, undefined, now))}`;

function wayTo(item: InboxItem): Way {
  // Its question is answered where it asks, and not on the list.
  const run = item.kind.startsWith("run_") ? item.about.run_id : null;
  return run === null
    ? { kind: "item", id: item.id }
    : { kind: "coding_run", id: run };
}

export function stateOfWork(
  { items, runs, writing, terminals }: GoesOn,
  now: number,
): WorkState | undefined {
  const [item] = items;
  if (item !== undefined) {
    const waits = !items.every(isQuiet);
    const about = runs.find(({ id }) => id === item.about.run_id);
    return {
      mark: waits ? "waits" : "news",
      words:
        items.length === 1 && about !== undefined
          ? ofRun(
              item.kind === "run_asks"
                ? { ...about, state: "needs_you" }
                : about,
              now,
            )
          : inProject(items),
      way: items.length === 1 ? wayTo(item) : { kind: "item", id: item.id },
      rank: waits ? 0 : 1,
    };
  }
  const isAtWork = ({ state }: Run) => WORKS.includes(state);
  const run = runs.find(isAtWork) ?? runs[0];
  if (run !== undefined) {
    const works = isAtWork(run);
    return {
      mark: works ? "works" : undefined,
      words:
        runs.length === 1
          ? ofRun(run, now)
          : `${runs.length} coding tools: ${small(sumWords(runs.map(({ state }) => state))).slice(0, -1)}`,
      way: { kind: "coding_run", id: run.id },
      rank: works ? 2 : 3,
    };
  }
  if (writing !== undefined)
    return {
      mark: "works",
      words: "An agent is writing",
      way: { kind: "session", id: writing },
      rank: 2,
    };
  const [terminal] = terminals;
  if (terminal === undefined) return undefined;
  return {
    mark: undefined,
    words:
      terminals.length === 1
        ? "A terminal is open"
        : `${terminals.length} terminals are open`,
    way: { kind: "terminal", id: terminal },
    rank: 3,
  };
}
