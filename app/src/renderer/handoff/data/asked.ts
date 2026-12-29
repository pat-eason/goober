// What a build was asked for, long after its start. The engine has kept it, and
// what it was asked for never changes: only what became of the tasks since does. A tool
// that was open can have got more than one plan, and those of several sessions.

import type { CodingRun, RunDecision, RunKickoff } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { hasCode } from "../../nav/data/problems.ts";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { goesOn, readRuns, useRuns } from "../../workarea/data/runs.ts";
import type { Watched } from "../../workarea/plan/parts.ts";
import { together } from "../../workarea/plan/together.ts";
import { useAllSends } from "./sends.ts";

/** One text that it was given. */
export interface Handed {
  /** Undefined for the one that it was started with. */
  send: string | undefined;
  /** In whose plan it was. Undefined for the plan of the session of the run. */
  session: string | undefined;
  /** When it was sent. Undefined for the one that it was started with. */
  at: number | undefined;
  kickoff: RunKickoff;
  decisions: readonly RunDecision[];
}

export interface AskedFor {
  is: "asked";
  run: string;
  /** The last one first. There is one at least. */
  texts: readonly Handed[];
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
  // It can be to this one, and the event names only what was sent.
  if (kind === "review_send.sent") return true;
  // What it does later on changes nothing. Whether it has begun does.
  const texts = known?.is === "asked" ? known.texts : [];
  if (id === run)
    return (
      !kind.startsWith("coding_run.") ||
      texts.some(({ kickoff }) => kickoff.start !== "started")
    );
  return texts.some(
    ({ kickoff, decisions }) =>
      kickoff.tasks.some(({ task_id }) => task_id === id) ||
      decisions.some((decision) => decision.id === id),
  );
}

async function ask(run: string): Promise<KnownRun> {
  try {
    const [tasks, decisions] = await Promise.all([
      call("tasks.of_run", { id: run }),
      call("decisions.of_run", { id: run }),
    ]);
    const { kickoff } = tasks.value;
    const { sent } = decisions.value;
    const texts: Handed[] = tasks.value.sent.map((each) => ({
      send: each.send_id,
      session: each.session_id,
      at: each.sent_at,
      kickoff: each.kickoff,
      // One without decisions is not in it.
      decisions:
        sent.find(({ send_id }) => send_id === each.send_id)?.decisions ?? [],
    }));
    if (kickoff !== null)
      texts.push({
        send: undefined,
        session: undefined,
        at: undefined,
        kickoff,
        decisions: decisions.value.decisions,
      });
    return texts.length === 0 ? { is: "nothing" } : { is: "asked", run, texts };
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

/**
 * The session in whose plan it can be read what this one was asked for last. Null when
 * there is nothing to read.
 */
export function askedIn(run: string): Watched<string | null> {
  const { watch, now } = askedOf(run);
  return {
    watch,
    now: () => {
      const known = now();
      if (known === undefined) return undefined;
      if (known.is !== "asked") return null;
      const own = readRuns().get(run)?.session_id;
      return known.texts[0]?.session ?? own ?? null;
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

/** One text from a plan, and the run that has it. */
export interface Build {
  run: CodingRun;
  text: Handed;
  /** When it got that. */
  at: number;
}

/**
 * Those that a plan was handed to and whose program is still there, the newest first,
 * each with what it got last from this plan. Undefined until all of them are known.
 */
export function useAtWork(session: string): readonly Build[] | undefined {
  const here = useMemo(() => [session], [session]);
  const seen = new Set<string>();
  return useBuilds(here)?.filter(({ run }) => {
    const isNew = !seen.has(run.id);
    seen.add(run.id);
    return isNew && goesOn(run);
  });
}

/**
 * All that was handed off from these plans, the last one first. Undefined until all of
 * it is known.
 */
export function useBuilds(
  sessions: readonly string[],
): readonly Build[] | undefined {
  const runs = useRuns();
  const sends = useAllSends(sessions);
  const builds = sessions.flatMap((session) =>
    buildsOf(runs.values(), session),
  );
  // Those that were open already can be of another session, or of none.
  const sent = (sends ?? []).flatMap(({ items }) =>
    items.filter(({ send }) => send.state === "sent").map(({ run }) => run),
  );
  const ids = [...new Set([...builds, ...sent].map(({ id }) => id))].join(" ");
  const { watch, now } = useMemo(
    () => together(ids === "" ? [] : ids.split(" ").map(askedOf)),
    [ids],
  );
  const known = useSyncExternalStore(watch, now);
  if (sends === undefined || known === undefined) return undefined;
  return known
    .flatMap((asked): Build[] => {
      if (asked?.is !== "asked") return [];
      const run = runs.get(asked.run);
      if (run === undefined) return [];
      return asked.texts
        .filter(({ session }) =>
          sessions.includes(session ?? run.session_id ?? ""),
        )
        .map((text) => ({ run, text, at: text.at ?? run.created_at }));
    })
    .sort((a, b) => b.at - a.at);
}
