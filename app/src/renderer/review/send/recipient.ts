// Who can get what the user has written about a folder: the coding tool that works
// in it, one that did and can go on, or a new one. And whoever takes part in the
// session that the user is in.

import type {
  CodingRun,
  Project,
  ProjectFolder,
  ReviewSend,
  ReviewTarget,
  Session,
} from "@goober/protocol";
import { useMemo, useState } from "react";
import { useKnownTools } from "../../handoff/tools.ts";
import { plainName } from "../../identifiers/names.tsx";
import { type AgentEntry, useAll, useOne } from "../../nav/data/workspace.ts";
import { nameOf } from "../../tools/names.ts";
import { areRunsKnown, goesOn, useRuns } from "../../workarea/data/runs.ts";
import { SOME_TOOL } from "../words.ts";

export type Recipient =
  | { kind: "run"; run: CodingRun }
  /** Without a tool nobody knows yet which one there is. */
  | { kind: "new_run"; tool: string | undefined }
  /** Answers in a new thread of this session. */
  | { kind: "agent"; session: string; agent: AgentEntry };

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

/** Those who can answer in this session, in its order. */
export function agentsIn(
  session: Session | undefined,
  agents: ReadonlyMap<string, AgentEntry>,
  project: string,
): Recipient[] {
  if (session?.state !== "open" || session.project_id !== project) return [];
  return session.agents.flatMap((id): Recipient[] => {
    const agent = agents.get(id);
    if (agent === undefined || agent.archived) return [];
    return [{ kind: "agent", session: session.id, agent }];
  });
}

/** Undefined when it is no tool, and when nobody knows which one. */
export const toolOf = (it: Recipient): string | undefined => {
  if (it.kind === "agent") return undefined;
  return it.kind === "run" ? it.run.tool : it.tool;
};

/** What it is called in a sentence. */
export function whoIs(it: Recipient | undefined, tool = it && toolOf(it)) {
  if (it?.kind === "agent") return plainName(it.agent.name);
  return tool === undefined ? SOME_TOOL : nameOf(tool);
}

/** Tells one from the others. */
export function idOf(it: Recipient): string {
  if (it.kind === "agent") return it.agent.id;
  return it.kind === "run" ? it.run.id : "new";
}

export function targetOf(
  it: Recipient,
  session: string | undefined,
): ReviewTarget {
  switch (it.kind) {
    case "run":
      return { kind: "run", run_id: it.run.id };
    case "agent":
      return {
        kind: "chat",
        session_id: it.session,
        agent_ids: [it.agent.id],
      };
    case "new_run":
      return {
        kind: "new_run",
        ...(it.tool !== undefined && { tool: it.tool }),
        ...(session !== undefined && { session_id: session }),
      };
  }
}

/** The coding tools alone. */
function useTools(project: Project, folder: ProjectFolder): Recipients {
  const runs = useRuns();
  const { tool } = useKnownTools(project);
  return useMemo(
    () => recipientsIn(runs.values(), folder, tool),
    [runs, folder, tool],
  );
}

/** Most likely it is for whoever has made the change, so the tools come first. */
function useRecipients(
  project: Project,
  folder: ProjectFolder,
  session: string | undefined,
): Recipients {
  const [first, ...others] = useTools(project, folder);
  const agents = useAll("agents");
  const open = useOne("sessions", session ?? "");
  const { id } = project;
  const those = useMemo(() => agentsIn(open, agents, id), [open, agents, id]);
  return [first, ...others, ...those];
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
  /** Whoever is in it can get this as well. */
  session: string | undefined,
): HeldRecipient {
  const recipients = useRecipients(project, folder, session);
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

const together = new Intl.ListFormat("en");

/**
 * What the tool is called that got something, or that is to get it, or the agents
 * who did. Undefined when nobody can say.
 */
export function useToolNames(
  project: Project,
  folder: ProjectFolder,
): (send?: Pick<ReviewSend, "run_id" | "thread">) => string | undefined {
  const runs = useRuns();
  const agents = useAll("agents");
  const [first] = useTools(project, folder);
  return (send) => {
    if (send?.thread) {
      const all = send.thread.agent_ids.flatMap((id) => agents.get(id) ?? []);
      if (all.length === 0) return undefined;
      return together.format(all.map(({ name }) => plainName(name)));
    }
    const run = send?.run_id == null ? undefined : runs.get(send.run_id);
    const tool = run?.tool ?? toolOf(first);
    return tool === undefined ? undefined : nameOf(tool);
  };
}
