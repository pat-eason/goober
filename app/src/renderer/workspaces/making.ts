// Making a project takes git a moment, and in a large repository a long one. The
// user need not wait for that on the form: the project is there as soon as the
// engine has written it down, and its screen shows how it goes on.

import type { CreateProject } from "@goober/protocol";
import { written } from "../identifiers/names.tsx";
import { createProject, readAll, watchThings } from "../nav/data/workspace.ts";
import { goTo } from "../nav/places.ts";
import type { Area } from "../workarea/data/area.ts";
import { areaOnDisplay } from "../workarea/data/areas.ts";
import type { Then } from "./then-open.tsx";
import { isComing, startWork, type Work } from "./when-ready.ts";

/**
 * Resolves as soon as the project is there, and rejects when it can't be made.
 * That can also come later, once git has tried: `made` tells how it ended.
 */
export async function beginProject(
  params: CreateProject,
): Promise<{ id: string; made: Promise<string> }> {
  const before = new Set(readAll("projects").keys());
  const name = params.name.trim();
  const made = createProject(params);
  const appeared = new Promise<string>((resolve) => {
    const look = () => {
      for (const { id, name: its, workspace } of readAll("projects").values())
        if (
          !before.has(id) &&
          isComing(workspace.state) &&
          "repository_id" in params.workspace &&
          workspace.repository_id === params.workspace.repository_id &&
          written(its) === name
        )
          resolve(id);
    };
    const stop = watchThings(look);
    made.finally(stop).catch(() => {});
  });
  return { id: await Promise.race([made, appeared]), made };
}

/** How long a screen may take to come. After that it starts all the same. */
const PATIENCE_MS = 3_000;
const PAUSE_MS = 20;

/** So that what starts in it knows how much room it has. */
async function isShown(area: Area): Promise<void> {
  const until = Date.now() + PATIENCE_MS;
  const there = () =>
    areaOnDisplay() === area && area.state().layout !== undefined;
  while (!there() && Date.now() < until)
    await new Promise((done) => setTimeout(done, PAUSE_MS));
}

/** Take the user to a work area, unless they are there with one of its tabs. */
export async function goToArea(address: string, area: Area): Promise<void> {
  if (areaOnDisplay() !== area) goTo(address);
  await isShown(area);
}

/** The same, and start something in it. */
export async function goAndStart(
  address: string,
  area: Area,
  project: string,
  work: Work,
): Promise<void> {
  await goToArea(address, area);
  await startWork(area, project, work);
}

// What was typed for a project that could not be made --------------------------------

/** All that the form needs to be as it was. */
export interface Draft {
  readonly name: string | undefined;
  readonly channel: string | undefined;
  readonly repository: string;
  readonly base: string | undefined;
  readonly branch: string | undefined;
  /** The name of one that is there, if one of those was to be opened. */
  readonly existing: string | undefined;
  readonly opens: Then | undefined;
  /** Whether its agents may read its files. */
  readonly reads: boolean;
  /** What was written into its message box meanwhile, and not sent. */
  readonly message: string;
}

let unmade: { draft: Draft; error: unknown } | undefined;

/** For the form that opens next. */
export const keepUnmade = (draft: Draft, error: unknown): void => {
  unmade = { draft, error };
};

/** Once: the one after that begins anew. */
export function takeUnmade(): typeof unmade {
  const kept = unmade;
  unmade = undefined;
  return kept;
}
