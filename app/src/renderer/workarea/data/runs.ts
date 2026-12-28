// The coding runs that the engine has, kept as everything else of the engine is:
// see nav/data/mirror.ts.

import type { CodingRun, CodingRunState, Versioned } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { type Kind, Mirror } from "../../nav/data/mirror.ts";
import { pages, unlessGone } from "../../nav/data/workspace.ts";
import { call, follow } from "../../shell/engine.ts";

const runs: Kind<CodingRun> = {
  all: () => pages((page) => call("coding_run.list", page)),
  one: (id) =>
    unlessGone("coding_run_not_found", call("coding_run.get", { id })),
  about: (event) =>
    event.entity_type === "coding_run" ? event.entity_id : undefined,
};

const mirror = new Mirror({ runs }, follow);
let started = false;

/** Nothing is asked for before somebody wants to know, and from then on. */
export function watchRuns(changed: () => void): () => void {
  if (!started) {
    started = true;
    window.goober.onStatus(({ state }) => {
      if (state === "connected") mirror.connected();
    });
  }
  return mirror.watch(changed);
}

export const readRuns = (): ReadonlyMap<string, CodingRun> =>
  mirror.state().things.runs;

export const useRuns = (): ReadonlyMap<string, CodingRun> =>
  useSyncExternalStore(watchRuns, readRuns, readRuns);

/** What the engine has just said about one, before the event for it comes. */
export const learnRun = (answer: Versioned<CodingRun>): void =>
  mirror.put("runs", answer.value.id, answer);

/** Whether the app knows yet which there are. */
export const areRunsKnown = (): boolean => mirror.state().phase === "ready";

const OVER: ReadonlySet<CodingRunState> = new Set(["parked", "ended", "lost"]);

/** Its program is there, whatever it does. */
export const goesOn = ({ state }: Pick<CodingRun, "state">): boolean =>
  !OVER.has(state);
