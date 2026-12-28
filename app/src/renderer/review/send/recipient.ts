// Who can get what the user has written about a folder: the coding tool that works
// in it, one that did and can go on, or a new one.

import type {
  CodingRun,
  Project,
  ProjectFolder,
  ReviewSend,
  ReviewTarget,
} from "@goober/protocol";
import { useMemo } from "react";
import { useKnownTools } from "../../handoff/tools.ts";
import { nameOf } from "../../tools/names.ts";
import { goesOn, useRuns } from "../../workarea/data/runs.ts";

export type Recipient =
  | { kind: "run"; run: CodingRun }
  /** Without a tool nobody knows yet which one there is. */
  | { kind: "new_run"; tool: string | undefined };

/** The first one is meant until the user chooses another one. */
export type Recipients = readonly [Recipient, ...Recipient[]];

/** As many of those that ended as anybody can tell from each other. */
const PAST = 3;

const isIn = (run: CodingRun, { path }: ProjectFolder): boolean => {
  if (run.folder === "purged" || path === "purged") return false;
  const [folder, top] = [run.folder.text, path.text];
  return folder === top || folder.startsWith(`${top}/`);
};

/**
 * First comes who most likely has made the change. While a tool is there no new one
 * is offered, because two of them in one folder get into each other's way.
 */
export function recipientsIn(
  runs: Iterable<CodingRun>,
  folder: ProjectFolder,
  usual: string | undefined,
): Recipients {
  const own = [...runs]
    .filter((run) => isIn(run, folder))
    .sort((a, b) => b.changed_at - a.changed_at)
    .map((run) => ({ kind: "run", run }) as const);
  const [live, ...others] = own.filter(({ run }) => goesOn(run));
  if (live) return [live, ...others];
  const anew = { kind: "new_run", tool: usual } as const;
  const [last, ...past] = own
    .filter(({ run }) => run.can_resume)
    .slice(0, PAST);
  return last ? [last, ...past, anew] : [anew];
}

export const toolOf = (it: Recipient): string | undefined =>
  it.kind === "run" ? it.run.tool : it.tool;

/** Tells one from the others. */
export const idOf = (it: Recipient): string =>
  it.kind === "run" ? it.run.id : "new";

export const targetOf = (
  it: Recipient,
  session: string | undefined,
): ReviewTarget =>
  it.kind === "run"
    ? { kind: "run", run_id: it.run.id }
    : {
        kind: "new_run",
        ...(it.tool !== undefined && { tool: it.tool }),
        ...(session !== undefined && { session_id: session }),
      };

export function useRecipients(
  project: Project,
  folder: ProjectFolder,
): Recipients {
  const runs = useRuns();
  const { tool } = useKnownTools(project);
  return useMemo(
    () => recipientsIn(runs.values(), folder, tool),
    [runs, folder, tool],
  );
}

/**
 * What the tool is called that got something, or that is to get it. Undefined when
 * nobody can say.
 */
export function useToolNames(
  project: Project,
  folder: ProjectFolder,
): (send?: Pick<ReviewSend, "run_id">) => string | undefined {
  const runs = useRuns();
  const [first] = useRecipients(project, folder);
  return (send) => {
    const run = send?.run_id == null ? undefined : runs.get(send.run_id);
    const tool = run?.tool ?? toolOf(first);
    return tool === undefined ? undefined : nameOf(tool);
  };
}
