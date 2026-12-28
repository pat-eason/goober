// The decisions of a project, as the engine has them. Each place that shows one
// reads it from here, so the conversation, the plan and a second window can never
// say different things about it for longer than an answer takes.
//
// Nothing is shown before the engine has done it. Everything the user does goes
// with what was on their screen. If it is another one by now nothing is done, and
// they get to see how it is.

import type {
  Decision,
  DecisionList,
  PastDecisionState,
  Versioned,
} from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { hasCode } from "../../nav/data/problems.ts";
import { call } from "../../shell/engine.ts";

/** Many events come with one deletion. */
const TOGETHER_MS = 30;

/**
 * Whether it can change what a decision says of itself: its own events, those of
 * the message that tells the agents, and where it was asked.
 */
function canChange(message: Delivery): boolean {
  // Being put off is no event of the log.
  if (message.push === "live") return message.kind === "inbox.changed";
  if (message.push !== "event") return false;
  const { kind, data } = message;
  if (/^(decision|thread)\.|^(message|session)\.purged$/.test(kind))
    return true;
  if (kind === "message.queued") return data.decision_id !== undefined;
  return kind === "message.placed" || kind === "coding_run.started";
}

const known = new Map<string, Asked<Versioned<Decision>>>();

function decisionBy(id: string): Asked<Versioned<Decision>> {
  let one = known.get(id);
  if (one === undefined) {
    const asked: Asked<Versioned<Decision>> = new Asked(
      async () => newest(asked.now(), await call("decisions.get", { id })),
      canChange,
      TOGETHER_MS,
    );
    one = asked;
    known.set(id, one);
  }
  return one;
}

/** An answer that was under way can be from before what the user just did. */
const newest = (
  before: Versioned<Decision> | undefined,
  answer: Versioned<Decision>,
): Versioned<Decision> =>
  before !== undefined && before.seq > answer.seq ? before : answer;

/** Undefined until it is known. */
export function useDecision(id: string): Decision | undefined {
  const { watch, now } = decisionBy(id);
  return useSyncExternalStore(watch, now)?.value;
}

// What the user does with one -----------------------------------------------------

/** One of its answers, or what the user has written instead. */
export type Choice = { position: number } | { own_text: string };

/** False when it was not as the user had read it, and nothing was done. */
async function change(
  { id }: Decision,
  sent: Promise<Versioned<Decision>>,
): Promise<boolean> {
  const one = decisionBy(id);
  try {
    one.put(newest(one.now(), await sent));
    return true;
  } catch (error) {
    if (!hasCode(error, "decision_stale")) throw error;
    one.put(newest(one.now(), await call("decisions.get", { id })));
    return false;
  }
}

/**
 * `goesOn` is the agent that replies to it, which costs money. Without one nobody
 * does.
 */
export const answer = (
  decision: Decision,
  choice: Choice,
  goesOn: string | undefined,
): Promise<boolean> =>
  change(
    decision,
    call("decisions.answer", {
      decision_id: decision.id,
      revision: decision.revision,
      ...choice,
      ...(goesOn === undefined ? {} : { go_on_with: goesOn }),
    }),
  );

/** Another answer than the one that counts now. */
export const answerAnew = (
  decision: Decision,
  choice: Choice,
): Promise<boolean> =>
  change(
    decision,
    call("decisions.change", {
      decision_id: decision.id,
      revision: decision.revision,
      from: decision.decided?.position ?? 0,
      ...choice,
    }),
  );

const shown = ({ id, revision, state, decided }: Decision) => ({
  decision_id: id,
  revision,
  state,
  position: decided?.position ?? null,
});

export const reopen = (decision: Decision): Promise<boolean> =>
  change(decision, call("decisions.reopen", shown(decision)));

export const drop = (decision: Decision): Promise<boolean> =>
  change(decision, call("decisions.drop", shown(decision)));

// Those of a project ------------------------------------------------------------

type Known = Versioned<DecisionList>;
const lists = new Map<string, Asked<Known>>();

/** The open ones of all plans of the project. */
export function openOf(project: string): Asked<Known> {
  let list = lists.get(project);
  if (list === undefined) {
    list = new Asked(
      () => call("decisions.list", { project_id: project, scope: "all" }),
      canChange,
      TOGETHER_MS,
    );
    lists.set(project, list);
  }
  return list;
}

export function useOpenOf(project: string): DecisionList | undefined {
  const { watch, now } = openOf(project);
  return useSyncExternalStore(watch, now)?.value;
}

export interface Past {
  /** What changed last comes first. */
  decisions: readonly Decision[];
  hasMore: boolean;
}

const PAGE = 100;
const pasts = new Map<string, Asked<Past>>();
const wanted = new Map<string, number>();

/** Those that the user has decided or dropped, and more of them when asked for. */
export function pastOf(project: string, state: PastDecisionState): Asked<Past> {
  const key = `${project} ${state}`;
  let past = pasts.get(key);
  if (past === undefined) {
    past = new Asked(
      () => read(project, state, wanted.get(key) ?? 1),
      canChange,
      TOGETHER_MS,
    );
    pasts.set(key, past);
  }
  return past;
}

async function read(
  project_id: string,
  state: PastDecisionState,
  pages: number,
): Promise<Past> {
  const decisions: Decision[] = [];
  let after: number | null = null;
  let page = 0;
  do {
    const found: { items: Decision[]; next: number | null } = await call(
      "decisions.past",
      {
        project_id,
        scope: "all",
        state,
        limit: PAGE,
        ...(after === null ? {} : { after }),
      },
    );
    decisions.push(...found.items);
    after = found.next;
    page += 1;
  } while (after !== null && page < pages);
  return { decisions, hasMore: after !== null };
}

export function usePast(project: string, state: PastDecisionState) {
  const asked = useMemo(() => pastOf(project, state), [project, state]);
  return {
    past: useSyncExternalStore(asked.watch, asked.now),
    more() {
      const key = `${project} ${state}`;
      wanted.set(key, (wanted.get(key) ?? 1) + 1);
      asked.soon();
    },
  };
}
