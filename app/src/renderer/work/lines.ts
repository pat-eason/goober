// What the lists of work are made of, for Home and for the page of all projects.

import type { Project } from "@goober/protocol";
import { useState, useSyncExternalStore } from "react";
import { useNow } from "../drawer/pull-request/glance.ts";
import { useInbox } from "../inbox/data/inbox.ts";
import { useAll } from "../nav/data/workspace.ts";
import { areRunsKnown, watchRuns } from "../workarea/data/runs.ts";
import { useOverview } from "./data.ts";
import { useGoingOn } from "./going-on.ts";
import type { Line } from "./list.tsx";
import { stateOfWork } from "./state.ts";

/** GitHub is asked about so many of them, and no more: the engine has a limit. */
const ASKED = 6;

/** Whether it is known what runs. */
export const useKnowsRuns = (): boolean =>
  useSyncExternalStore(watchRuns, areRunsKnown);

export interface Work {
  /** The one in which something happened last is the first. */
  lines: readonly Line[];
  lineOf: (project: Project) => Line;
  now: number;
  /** It is all as it is now, and not from before this screen. */
  isKnown: boolean;
}

export function useWork(): Work {
  const overview = useOverview();
  const goesOn = useGoingOn();
  const projects = useAll("projects");
  const now = useNow();
  const [from] = useState(Date.now);
  const [knowsRuns, inbox] = [useKnowsRuns(), useInbox()];
  const items = overview?.items ?? [];
  const lineOf = (project: Project): Line => ({
    project,
    item: items.find(({ project_id }) => project_id === project.id),
    state: stateOfWork(goesOn(project.id), now),
  });
  return {
    lines: items.flatMap(({ project_id }) => {
      const project = projects.get(project_id);
      return project === undefined ? [] : [lineOf(project)];
    }),
    lineOf,
    now,
    isKnown: knowsRuns && inbox !== undefined && (overview?.at ?? 0) >= from,
  };
}

/** Those of the lines on the screen that Goober may ask GitHub about. */
export const askedOf = (shown: readonly Line[]): ReadonlySet<string> =>
  new Set(
    shown
      .filter(({ item }) => item?.pr_status_on)
      .slice(0, ASKED)
      .map(({ project }) => project.id),
  );
