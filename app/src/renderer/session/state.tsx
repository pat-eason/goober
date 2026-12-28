// What goes on in a session, as one mark and in words. The sidebar and Home both
// have it from here, so a session never says one thing there and another here.
//
// What waits is counted by tabs, by the same rule that marks them. A click on the
// row leads to the session, and its tabs say where.

import type { RecentSession, Session } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { Asked } from "../nav/data/asked.ts";
import { call } from "../shell/engine.ts";
import {
  type Activity,
  useActivity,
  useOutsideSessions,
} from "../workarea/data/marks.ts";
import { Mark, type State } from "../workarea/state-mark.tsx";
import "./session.css";

/** Several events come at once. */
const TOGETHER_MS = 200;
/** What was said last, and which sessions there are to go on with. */
const ABOUT = ["message", "burst", "session", "project", "channel"];

interface Recent {
  /** When this was so. */
  at: number;
  items: readonly RecentSession[];
}

export const recentSessions = new Asked<Recent>(
  async () => {
    const { value } = await call("session.recent", {});
    return { at: Date.now(), items: value };
  },
  (message) => message.push === "event" && ABOUT.includes(message.entity_type),
  TOGETHER_MS,
);

export interface SessionState {
  /** Undefined for a terminal that is only open. A dot says that work goes on. */
  mark: State | undefined;
  /** After the name of the session, as the end of a sentence. */
  words: string;
  /** Tabs that wait. */
  count: number;
}

const WAITS = "waits for your answer";

/** What matters most to the user, and undefined when nothing goes on. */
export function stateOf(
  { waiting, unsure, runs, terminals }: Activity,
  isWriting: boolean,
): SessionState | undefined {
  const count = waiting;
  if (waiting === 1) return { mark: "waits", words: WAITS, count };
  if (waiting > 1)
    return {
      mark: "waits",
      words: `${waiting} things wait for your answer`,
      count,
    };
  if (unsure > 0)
    return { mark: "unsure", words: "may be waiting for you", count };
  const works = (words: string): SessionState => ({
    mark: "works",
    words,
    count,
  });
  if (isWriting) return works("an agent is writing");
  if (runs === 1) return works("a coding agent is at work");
  if (runs > 1) return works(`${runs} coding agents are at work`);
  const open = (words: string) => ({ mark: undefined, words, count });
  if (terminals === 1) return open("a terminal is running");
  if (terminals > 1) return open(`${terminals} terminals are running`);
  return undefined;
}

/** An agent writes in one of them. */
function useIsWriting(...sessions: readonly string[]): boolean {
  const read = () =>
    recentSessions
      .now()
      ?.items.some(
        ({ id, doing }) => doing === "writing" && sessions.includes(id),
      ) ?? false;
  return useSyncExternalStore(recentSessions.watch, read, read);
}

export function useSessionState({
  id,
  project_id,
}: Session): SessionState | undefined {
  const activity = useActivity({ session: id }, project_id);
  return stateOf(activity, useIsWriting(id));
}

/**
 * For the row of a project: what no session of it has on its own row. With `both`
 * it is the row of that session as well. Those that are `hidden` have none.
 */
export function useProjectState(
  project: string,
  both: Session | undefined,
  hidden: readonly Session[],
): SessionState | undefined {
  const { id = "" } = both ?? {};
  const own = useActivity({ session: id }, both && project);
  const outside = useOutsideSessions(project, hidden);
  const all = {
    waiting: own.waiting,
    unsure: own.unsure + outside.unsure,
    runs: own.runs + outside.runs,
    terminals: own.terminals + outside.terminals,
  };
  return stateOf(all, useIsWriting(id, ...hidden.map(({ id }) => id)));
}

/** For a row that leads to several sessions, by how many things wait there. */
export const stateOfMore = (count: number): SessionState | undefined =>
  count === 0
    ? undefined
    : {
        mark: "waits",
        words:
          count === 1
            ? "one waits for your answer"
            : `${count} things there wait for your answer`,
        count,
      };

/** At the end of a row that has no room for the words. */
export function RowState({
  state: { mark, words, count },
}: {
  state: SessionState;
}) {
  return (
    <span
      className="row-state"
      title={sentence(words)}
      data-many={count > 1 || undefined}
    >
      {count > 1 && <span aria-hidden="true">{count}</span>}
      {mark !== undefined && <Mark state={mark} />}
      <span className="unseen">, {words}</span>
    </span>
  );
}

const sentence = (words: string): string =>
  words.charAt(0).toUpperCase() + words.slice(1);
