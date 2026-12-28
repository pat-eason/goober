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
  /** Below the words: what a tool works on, or what goes on beside the first. */
  more?: string;
  way: Way;
  /** What the user wants to see first has the smallest one. */
  rank: number;
}

type Run = Pick<CodingRun, "id" | "tool" | "state" | "changed_at"> & {
  /** What it says that it works on, or how the user calls it. */
  title?: string | undefined;
};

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

/** "Claude Code: at work, 6 min", or without its name above what it works on. */
function ofRun(run: Run, now: number): Pick<WorkState, "words" | "more"> {
  const words = runWords(run, undefined, now);
  return run.title === undefined
    ? { words: `${nameOf(run.tool)}: ${small(words)}` }
    : { words, more: run.title };
}

const isAtWork = ({ state }: Run) => WORKS.includes(state);

const ENDED: Partial<Record<InboxItem["kind"], string>> = {
  run_cut_off: "ended early",
  run_finished: "finished",
};

/**
 * A program that is gone is in no run that goes on. It is said in the same form and
 * as short as what the others do.
 */
function hasEnded([item, ...others]: readonly InboxItem[]): string | undefined {
  const words = item && others.length === 0 ? ENDED[item.kind] : undefined;
  return words && `${nameOf(item?.about.tool ?? "")}: ${words}`;
}

/** Work has stopped for the first one, so that is the one to name. */
const ofMany = (
  items: readonly InboxItem[],
): Pick<WorkState, "words" | "more"> => ({
  words: inProject(items.slice(0, 1)),
  ...(items.length > 1 && { more: `And ${items.length - 1} more` }),
});

/** News must not hide that something is at work. */
function besides(runs: readonly Run[]): Pick<WorkState, "more"> {
  const [first, ...others] = runs.filter(isAtWork);
  if (first === undefined) return {};
  return {
    more:
      others.length > 0
        ? `${others.length + 1} at work`
        : `At work: ${first.title ?? nameOf(first.tool)}`,
  };
}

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
      ...(items.length === 1 && about !== undefined
        ? ofRun(
            item.kind === "run_asks" ? { ...about, state: "needs_you" } : about,
            now,
          )
        : waits
          ? ofMany(items)
          : { words: hasEnded(items) ?? inProject(items), ...besides(runs) }),
      // What work waits for is said alone. The rest is a list, and that is on Home.
      way:
        waits || items.length === 1
          ? wayTo(item)
          : { kind: "item", id: item.id },
      rank: waits ? 0 : 1,
    };
  }
  const run = runs.find(isAtWork) ?? runs[0];
  if (run !== undefined) {
    const works = isAtWork(run);
    return {
      mark: works ? "works" : undefined,
      ...(runs.length === 1
        ? ofRun(run, now)
        : {
            words: `${runs.length} coding tools: ${small(sumWords(runs.map(({ state }) => state))).slice(0, -1)}`,
          }),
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
