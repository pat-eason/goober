// Who can get what the user has written about a folder: the coding tool that works
// in it, one that did and can go on, or a new one.

import type {
  CodingRun,
  Project,
  ProjectFolder,
  ReviewSend,
  ReviewTarget,
} from "@goober/protocol";
import { useMemo, useState } from "react";
import { useKnownTools } from "../../handoff/tools.ts";
import { nameOf } from "../../tools/names.ts";
import { areRunsKnown, goesOn, useRuns } from "../../workarea/data/runs.ts";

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

export interface HeldRecipient {
  recipients: Recipients;
  /**
   * Undefined while nobody knows yet who there is, and once the one that was meant
   * can't get it any more.
   */
  to: Recipient | undefined;
  /** The one that was meant, also when it is gone. */
  meant: Recipient | undefined;
  choose: (it: Recipient) => void;
}

/**
 * Who gets it, from the moment at which the page opens. Whatever begins or ends
 * after that, nobody else takes that place: only the user chooses another one.
 */
export function useHeldRecipient(
  project: Project,
  folder: ProjectFolder,
): HeldRecipient {
  const recipients = useRecipients(project, folder);
  const [meant, choose] = useState<Recipient>();
  const held = holdOn(meant, recipients, areRunsKnown());
  if (held.meant !== meant) choose(held.meant);
  return { recipients, ...held, choose };
}

/** What it is after `meant`, now that these are the ones there are. */
export function holdOn(
  meant: Recipient | undefined,
  recipients: Recipients,
  areKnown: boolean,
): Pick<HeldRecipient, "to" | "meant"> {
  if (meant === undefined)
    return areKnown
      ? { to: recipients[0], meant: recipients[0] }
      : { to: undefined, meant };
  const now = recipients.find((it) => idOf(it) === idOf(meant));
  // What it does and what it is called can change, and it stays the same one.
  if (now?.kind !== "new_run") return { to: now, meant };
  // Which tool a new one is can become known, and is never another one after that.
  return toolOf(meant) === undefined && now.tool !== undefined
    ? { to: now, meant: now }
    : { to: meant, meant };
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
