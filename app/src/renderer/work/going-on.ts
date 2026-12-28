// What goes on in every project, from where the sidebar and the tabs have it.

import type { CodingRun } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import { useInbox } from "../inbox/data/inbox.ts";
import { useAll } from "../nav/data/workspace.ts";
import { recentSessions } from "../session/state.tsx";
import { useTerminals } from "../terminal/data.ts";
import { goesOn, useRuns } from "../workarea/data/runs.ts";
import { titleOfRun } from "../workarea/kinds/coding-run.tsx";
import { type GoesOn, NOTHING } from "./state.ts";

/** The one that began to do what it does last. */
const newest = (a: CodingRun, b: CodingRun): number =>
  b.changed_at - a.changed_at;

export function useGoingOn(): (project: string) => GoesOn {
  const items = useInbox()?.items;
  const [runs, terminals] = [useRuns(), useTerminals()];
  const recent = useSyncExternalStore(recentSessions.watch, recentSessions.now);
  const sessions = useAll("sessions");
  return useMemo(() => {
    const waiting = Map.groupBy(items ?? [], ({ project_id }) => project_id);
    // Reads the terminals, so it is in here with them.
    const running = Map.groupBy(
      [...runs.values()]
        .filter(goesOn)
        .sort(newest)
        .map((run) => ({ ...run, title: titleOfRun(run) })),
      ({ project_id }) => project_id,
    );
    const open = Map.groupBy(
      [...terminals.values()].filter(
        ({ state, coding_run_id }) => state === "running" && !coding_run_id,
      ),
      ({ project_id }) => project_id,
    );
    const writing = new Map(
      (recent?.items ?? [])
        .filter(({ doing }) => doing === "writing")
        .map(({ id }) => [sessions.get(id)?.project_id, id]),
    );
    return (project) => ({
      ...NOTHING,
      items: waiting.get(project) ?? [],
      runs: running.get(project) ?? [],
      writing: writing.get(project),
      terminals: (open.get(project) ?? []).map(({ id }) => id),
    });
  }, [items, runs, terminals, recent, sessions]);
}
