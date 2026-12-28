// What a build was asked for, long after its start. The engine has kept it, and
// what it was asked for never changes: only what became of the tasks since does.

import type { CodingRun, RunDecision, RunKickoff } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { hasCode } from "../../nav/data/problems.ts";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { goesOn, useRuns } from "../../workarea/data/runs.ts";
import type { Watched } from "../../workarea/plan/parts.ts";
import { together } from "../../workarea/plan/together.ts";

export interface AskedFor {
  is: "asked";
  run: string;
  kickoff: RunKickoff;
  decisions: readonly RunDecision[];
}

export type KnownRun =
  | AskedFor
  /** It was started with nothing. The user told it in its terminal. */
  | { is: "nothing" }
  | { is: "gone" };

/** Many events come with one start. */
const TOGETHER_MS = 30;

/** So many of the newest builds of a session are looked at. */
export const MOST_RUNS = 50;

/** Deleted for good, and it can be in any of them. */
const isPurge = (message: Delivery): boolean =>
  message.push === "event" && message.kind.endsWith(".purged");

/** Whether this can be about something that was said before of this run. */
export function canChange(
  run: string,
  known: KnownRun | undefined,
  message: Delivery,
): boolean {
  if (message.push !== "event") return false;
  if (isPurge(message)) return true;
  const { kind, entity_id: id } = message;
  // What it does later on changes nothing. Whether it has begun does.
  if (id === run)
    return (
      !kind.startsWith("coding_run.") ||
      (known?.is === "asked" && known.kickoff.start !== "started")
    );
  return (
    known?.is === "asked" &&
    (known.kickoff.tasks.some(({ task_id }) => task_id === id) ||
      known.decisions.some((decision) => decision.id === id))
  );
}

async function ask(run: string): Promise<KnownRun> {
  try {
    const [tasks, decisions] = await Promise.all([
      call("tasks.of_run", { id: run }),
      call("decisions.of_run", { id: run }),
    ]);
    const { kickoff } = tasks.value;
    return kickoff === null
      ? { is: "nothing" }
      : { is: "asked", run, kickoff, decisions: decisions.value.decisions };
  } catch (error) {
    if (hasCode(error, "coding_run_not_found")) return { is: "gone" };
    throw error;
  }
}

const all = new Map<string, Asked<KnownRun | undefined>>();

function askedOf(run: string): Asked<KnownRun | undefined> {
  const known = all.get(run);
  if (known) return known;
  const made: Asked<KnownRun | undefined> = new Asked<KnownRun | undefined>(
    () => ask(run),
    (message) => canChange(run, made.now(), message),
    TOGETHER_MS,
  );
  all.set(run, made);
  return made;
}

// No copy of a text that was deleted for good stays here, also not of one that
// nobody looks at now.
listen((message) => {
  if (isPurge(message)) for (const asked of all.values()) asked.put(undefined);
});

/** Undefined until it is known. */
export function useAskedFor(run: string): KnownRun | undefined {
  const { watch, now } = askedOf(run);
  return useSyncExternalStore(watch, now);
}

/** Whether there is something to read about this one. */
export function wasAsked(run: string): Watched<boolean> {
  const { watch, now } = askedOf(run);
  return {
    watch,
    now: () => {
      const known = now();
      return known && known.is === "asked";
    },
  };
}

/** The builds of a session, the newest first. */
export function buildsOf(
  runs: Iterable<CodingRun>,
  session: string,
): CodingRun[] {
  return [...runs]
    .filter(({ session_id }) => session_id === session)
    .sort((a, b) => b.created_at - a.created_at)
    .slice(0, MOST_RUNS);
}

/**
 * Those of a plan whose program is still there, the newest first. Undefined until all
 * builds of the plan are known.
 */
export function useAtWork(session: string): ReturnType<typeof useBuilds> {
  const here = useMemo(() => [session], [session]);
  return useBuilds(here)?.filter(({ run }) => goesOn(run));
}

/** Those that were started from a plan. Undefined until all of them are known. */
export function useBuilds(
  sessions: readonly string[],
): readonly { run: CodingRun; asked: AskedFor }[] | undefined {
  const runs = useRuns();
  const builds = sessions.flatMap((session) =>
    buildsOf(runs.values(), session),
  );
  const ids = builds.map(({ id }) => id).join(" ");
  const { watch, now } = useMemo(
    () => together(ids === "" ? [] : ids.split(" ").map(askedOf)),
    [ids],
  );
  const known = useSyncExternalStore(watch, now);
  return known?.flatMap((asked) => {
    if (asked?.is !== "asked") return [];
    const run = runs.get(asked.run);
    return run ? [{ run, asked }] : [];
  });
}
