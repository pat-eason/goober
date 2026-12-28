// Everything that runs, in every project: the terminals and the coding tools. And
// the conversations of coding tools that have stopped and can go on, which are
// all there is after the Mac was restarted.

import type { CodingRun, Place } from "@goober/protocol";
import { useEffect, useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../preload/api.ts";
import { type ProjectBranch, tree } from "../nav/data/arrange.ts";
import { Asked } from "../nav/data/asked.ts";
import { useAll } from "../nav/data/workspace.ts";
import { call } from "../shell/engine.ts";
import * as terminals from "../terminal/data.ts";
import { goesOn, readRuns, useRuns } from "../workarea/data/runs.ts";
import { thingOf } from "../workarea/layout/tree.ts";

/** Of those that have stopped, the last ones. */
const STOPPED = 5;
const TOGETHER_MS = 200;

export interface Program {
  kind: "terminal" | "coding_run";
  id: string;
  /** Null in the home folder. */
  project: string | null;
  /** Only of a coding tool. */
  run: CodingRun | undefined;
}

const ofRun = (run: CodingRun): Program => ({
  kind: "coding_run",
  id: run.id,
  project: run.project_id,
  run,
});

function programs(
  all: terminals.Terminals,
  runs: ReadonlyMap<string, CodingRun>,
): Program[] {
  return [
    ...[...runs.values()].filter(goesOn).map(ofRun),
    ...[...all.values()]
      // The one of a coding tool is a part of that.
      .filter(({ state, coding_run_id: run }) => state === "running" && !run)
      .map(({ id, project_id }) => ({
        kind: "terminal" as const,
        id,
        project: project_id,
        run: undefined,
      })),
  ];
}

/** As things are now. */
export const programOf = (kind: string, id: string): Program | undefined =>
  programs(terminals.all(), readRuns()).find(
    (each) => each.kind === kind && each.id === id,
  );

const keyOf = ({ kind, id }: Pick<Program, "kind" | "id">) =>
  thingOf({ kind, ref: id });

const canMove = (message: Delivery): boolean =>
  message.push === "live"
    ? message.kind === "work_layout.changed"
    : message.push === "event" &&
      ["terminal", "coding_run", "session"].includes(message.entity_type);

/** Where the tab of each one is. Nothing for one without a tab. */
const places = new Asked<ReadonlyMap<string, Place | null>>(
  async () => {
    const all = programs(terminals.all(), readRuns());
    const found = all.map(async (each) => {
      const where = { kind: each.kind, ref: each.id };
      // It can be gone meanwhile.
      const { place } = await call("work_layout.find", where).catch(() => ({
        place: null,
      }));
      return [keyOf(each), place] as const;
    });
    return new Map(await Promise.all(found));
  },
  canMove,
  TOGETHER_MS,
);

export interface InSession {
  /** Undefined for those beside the page of a new one, or without a tab. */
  session: ProjectBranch["sessions"][number] | undefined;
  programs: Program[];
}

export interface InProject extends Pick<ProjectBranch, "project"> {
  sessions: InSession[];
}

export interface Everything {
  home: Program[];
  projects: InProject[];
  /** In projects that the sidebar doesn't show. They run all the same. */
  hidden: Program[];
  /** The newest first. */
  stopped: Program[];
}

const byAge = (a: Program, b: Program): number => (a.id < b.id ? -1 : 1);

/** In the order of the sidebar, and what is in a session in the order it began. */
export function arrange(
  all: readonly Program[],
  branches: readonly ProjectBranch[],
  placeOf: (program: Program) => Place | null | undefined,
): Omit<Everything, "stopped"> {
  const inOrder = all.toSorted(byAge);
  const sessionOf = (program: Program): string | undefined => {
    const place = placeOf(program);
    return typeof place === "object" && place !== null && "session" in place
      ? place.session
      : undefined;
  };
  const projects = branches.flatMap(({ project, sessions }) => {
    const own = inOrder.filter((each) => each.project === project.id);
    const groups = Map.groupBy(own, (program) => {
      const id = sessionOf(program);
      return sessions.find((each) => each.id === id);
    });
    const found = [undefined, ...sessions].flatMap((session) => {
      const programs = groups.get(session);
      return programs === undefined ? [] : [{ session, programs }];
    });
    return found.length === 0 ? [] : [{ project, sessions: found }];
  });
  const shown = new Set<string | null>(
    branches.map(({ project }) => project.id),
  );
  return {
    home: inOrder.filter(({ project }) => project === null),
    projects,
    hidden: inOrder.filter(
      ({ project }) => project !== null && !shown.has(project),
    ),
  };
}

/** The coding tools that have stopped for an answer, the one that waits longest first. */
export const longestWaiting = (all: readonly Program[]): Program[] =>
  all
    .filter(({ run }) => run?.state === "needs_you")
    .sort((a, b) => (a.run?.changed_at ?? 0) - (b.run?.changed_at ?? 0));

/** In no order. */
export function useRunning(): readonly Program[] {
  const [all, runs] = [terminals.useTerminals(), useRuns()];
  return useMemo(() => programs(all, runs), [all, runs]);
}

export function useEverything(): Everything {
  const runs = useRuns();
  const channels = useAll("channels");
  const known = useAll("projects");
  const sessions = useAll("sessions");
  const running = useRunning();
  const where = useSyncExternalStore(places.watch, places.now);
  const keys = running.map(keyOf).join();
  // biome-ignore lint/correctness/useExhaustiveDependencies: once for each new one.
  useEffect(() => places.soon(), [keys]);
  const arranged = useMemo(() => {
    const branches = tree(channels, known, sessions);
    return arrange(
      running,
      branches.flatMap(({ projects }) => projects),
      (program) => where?.get(keyOf(program)),
    );
  }, [running, channels, known, sessions, where]);
  const stopped = [...runs.values()]
    .filter(
      (run) =>
        !goesOn(run) &&
        run.can_resume &&
        known.get(run.project_id)?.state === "open",
    )
    .sort((a, b) => b.changed_at - a.changed_at)
    .slice(0, STOPPED)
    .map(ofRun);
  return { ...arranged, stopped };
}
