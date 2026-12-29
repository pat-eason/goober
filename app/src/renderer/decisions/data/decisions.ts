// The decisions of a project, as the engine has them. Each place that shows one
// reads it from here, so the conversation, the plan and a second window can never
// say different things about it for longer than an answer takes.
//
// Nothing is shown before the engine has done it. Everything the user does goes
// with what was on their screen. If it is another one by now nothing is done, and
// they get to see how it is.

import type {
  Decision,
  ListPastDecisions,
  Page,
  PlanScope,
  Versioned,
} from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { hasCode } from "../../nav/data/problems.ts";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { allDrafts, keepDraft } from "./drafts.ts";
import { write } from "./own.ts";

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

// What the user was writing goes with what is deleted for good.
listen((message) => {
  if (message.push !== "event") return;
  const { kind, entity_id: gone } = message;
  if (kind === "decision.purged") {
    keepDraft(gone, undefined);
    write(gone, undefined);
  }
  if (kind === "session.purged")
    for (const [id, { plan, from }] of allDrafts())
      if (plan === gone && from === undefined) keepDraft(id, undefined);
});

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
  const show = (answer: Versioned<Decision>) => {
    const now = newest(one.now(), answer);
    one.put(now);
    putOnBoard(now.value);
  };
  try {
    show(await sent);
    return true;
  } catch (error) {
    if (!hasCode(error, "decision_stale")) throw error;
    show(await call("decisions.get", { id }));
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

/**
 * Another answer than the one that counts now. With the one that counts and
 * somebody in `goesOn`, that agent goes on with it.
 */
export const answerAnew = (
  decision: Decision,
  choice: Choice,
  goesOn: string | undefined,
): Promise<boolean> =>
  change(
    decision,
    call("decisions.change", {
      decision_id: decision.id,
      revision: decision.revision,
      from: decision.decided?.position ?? 0,
      ...choice,
      ...(goesOn === undefined ? {} : { go_on_with: goesOn }),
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

/** Into the plan of another session, or into none. */
export const moveTo = (
  decision: Decision,
  to_session: string | null,
): Promise<boolean> =>
  change(
    decision,
    call("decisions.move", {
      decision_id: decision.id,
      revision: decision.revision,
      from_session: decision.plan_session_id,
      to_session,
    }),
  );

/** Builds are given it again, though its thread was let go. */
export const keep = (decision: Decision): Promise<boolean> =>
  change(decision, call("decisions.restore", { id: decision.id }));

/** The user gives it other words, once they have seen those that it has. */
export const reword = (
  decision: Decision,
  words: { question: string; answers: string[] },
): Promise<boolean> =>
  change(
    decision,
    call("decisions.edit", {
      decision_id: decision.id,
      revision: decision.revision,
      ...words,
    }),
  );

// Those of a project ------------------------------------------------------------

/** What is open and what is decided in all plans of a project, by number. */
export type Board = readonly Decision[];

const PAGE = 100;
const boards = new Map<string, Asked<Board>>();

/** All of it in one go, so none is missing for as long as it takes to decide it. */
export function boardOf(project_id: string): Asked<Board> {
  let board = boards.get(project_id);
  if (board === undefined) {
    board = new Asked(
      async () => {
        const scope = "all";
        const [open, decided] = await Promise.all([
          call("decisions.list", { project_id, scope }),
          past({ project_id, scope, state: "decided" }),
        ]);
        const all = [...open.value.open, ...decided];
        return byNumber([...new Map(all.map((one) => [one.id, one])).values()]);
      },
      canChange,
      TOGETHER_MS,
    );
    boards.set(project_id, board);
  }
  return board;
}

/**
 * At once, so that whoever has pressed a button sees what it did before the
 * keyboard goes on from there. The whole board is read again right after.
 */
function putOnBoard(decision: Decision): void {
  const board = boards.get(decision.project_id);
  const before = board?.now();
  if (board === undefined || before === undefined) return;
  const others = before.filter(({ id }) => id !== decision.id);
  board.put(
    decision.state === "dropped" ? others : byNumber([...others, decision]),
  );
}

const byNumber = (decisions: Decision[]): Board =>
  decisions.sort((a, b) => a.number - b.number);

export function useBoard(project: string): Board | undefined {
  const { watch, now } = boardOf(project);
  return useSyncExternalStore(watch, now);
}

/** Null is for those that are in no plan. */
export type Plan = string | null;

export const planIn = (board: Board, plan: Plan): Board =>
  board.filter(({ plan_session_id }) => plan_session_id === plan);

/** What is in the plan and counts there. The rest of it was set aside. */
export const isThere = ({ set_aside }: Decision): boolean => !set_aside;

export interface Dropped {
  /** How many there are, whether they are read or not. */
  count: number;
  /** What was dropped last comes first. Undefined before somebody looks. */
  decisions: readonly Decision[] | undefined;
}

/** All that are over, however many there are. */
async function past(
  of: Omit<ListPastDecisions, "after" | "limit">,
): Promise<Decision[]> {
  const decisions: Decision[] = [];
  let after: number | null = null;
  do {
    const found: Page<Decision> = await call("decisions.past", {
      ...of,
      limit: PAGE,
      ...(after === null ? {} : { after }),
    });
    decisions.push(...found.items);
    after = found.next;
  } while (after !== null);
  return decisions;
}

/**
 * Those that the user has dropped, of one plan or of the project. They are read
 * once somebody looks at them.
 */
export function useDropped(
  project_id: string,
  plan: Plan | "all",
  isOpened: boolean,
): Dropped | undefined {
  const asked = useMemo(() => {
    const scope: PlanScope =
      plan === "all" ? "all" : plan === null ? "none" : { session: plan };
    return new Asked<Dropped>(
      async () => {
        const [{ value }, found] = await Promise.all([
          call("decisions.list", { project_id, scope }),
          isOpened ? past({ project_id, scope, state: "dropped" }) : undefined,
        ]);
        return { count: value.dropped, decisions: found };
      },
      canChange,
      TOGETHER_MS,
    );
  }, [project_id, plan, isOpened]);
  return useSyncExternalStore(asked.watch, asked.now);
}
