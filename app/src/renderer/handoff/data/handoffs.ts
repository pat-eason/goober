// The handoffs of this window, one for each session, and what they begin with.

import type { CodingRun, Message } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { written } from "../../identifiers/names.tsx";
import { unsent } from "../../nav/data/unsent.ts";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { type Brief, Briefs, isWritten, type Kept } from "./briefs.ts";
import { Check, type CheckState } from "./check.ts";
import { Handoff, type HandoffState } from "./handoff.ts";
import { Reads } from "./reads.ts";
import { putSend, readSends } from "./sends.ts";

export const briefs = new Briefs(unsent);
window.addEventListener("storage", ({ key }) => briefs.changed(key));

export const reads = new Reads();

export const useRead = (session: string): ReadonlySet<string> =>
  useSyncExternalStore(reads.watch, () => reads.of(session));

const all = new Map<string, Handoff>();

/** Pages with a handoff on them, by session. */
const seen = new Map<string, number>();

export const isSeen = (session: string): boolean =>
  (seen.get(session) ?? 0) > 0 && document.visibilityState === "visible";

export function handoffOf(session: string): Handoff {
  const known = all.get(session);
  if (known) return known;
  const made = new Handoff(session, {
    preview: (wish) => call("handoff.preview", wish),
    confirm: (start) => call("handoff.confirm", start),
    runs: runsOf,
    sends: readSends,
  });
  made.isSeen = () => isSeen(session);
  made.wasSent = (sent, text) => {
    const waits = sent.send.state === "queued";
    putSend(session, { ...sent, text: waits ? text : null });
    if (waits) briefs.change(session, { waits: sent.send.id });
  };
  made.tasksOver = () => {
    checks.get(session)?.isOver();
    briefs.change(session, { tasks: undefined });
  };
  all.set(session, made);
  return made;
}

const checks = new Map<string, Check>();

export function checkOf(session: string, project: string): Check {
  const known = checks.get(session);
  if (known) return known;
  const made = new Check(
    { project_id: project, session_id: session },
    {
      review: (params) => call("tasks.review", params),
      leaveOut: (params) => call("tasks.leave_out", params),
      confirm: (params) => call("tasks.confirm", params),
    },
  );
  checks.set(session, made);
  return made;
}

export const useCheck = (session: string, project: string): CheckState => {
  const { watch, state } = checkOf(session, project);
  return useSyncExternalStore(watch, state);
};

/** The page is there until the answer is called. */
export function noteSeen(session: string): () => void {
  seen.set(session, (seen.get(session) ?? 0) + 1);
  handoffOf(session).lookIfOld();
  return () => {
    seen.set(session, (seen.get(session) ?? 1) - 1);
  };
}

async function runsOf(session: string): Promise<readonly CodingRun[]> {
  const project = (await call("session.get", { id: session })).value.project_id;
  // The newest first, and what is looked for has just begun.
  const { items } = await call("coding_run.list", { project_id: project });
  return items.filter((run) => run.session_id === session);
}

export const useKept = (session: string): Kept =>
  useSyncExternalStore(briefs.watch, () => briefs.of(session));

export const useHandoff = (session: string): HandoffState => {
  const { watch, state } = handoffOf(session);
  return useSyncExternalStore(watch, state);
};

// What is different by now ---------------------------------------------------------

/** Several events come at once. */
const TOGETHER = 250;
let looking: ReturnType<typeof setTimeout> | undefined;

/** A change is on the page before somebody presses Start, if there is time. */
function lookSoon(): void {
  if (looking !== undefined) return;
  looking = setTimeout(() => {
    looking = undefined;
    for (const handoff of all.values()) handoff.changed();
  }, TOGETHER);
}

const COUNTS =
  /^(task|decision|document|thread|coding_run|project|workspace|session)\./;

/** Deleted for good, and it can be in any of the texts that are here. */
const GONE = /^(message|task|decision|document|session|project)\.purged$/;

/** The checks that somebody looks at. The others begin with a look. */
function checkAgain(): void {
  for (const [session, check] of checks) if (isSeen(session)) check.changed();
}

listen((message) => {
  if (message.push === "subscribed") {
    for (const handoff of all.values()) handoff.connected();
    checkAgain();
    return;
  }
  if (message.push !== "event") return;
  const { kind, entity_id: id } = message;
  if (GONE.test(kind)) {
    reads.forgetAll();
    for (const handoff of all.values()) handoff.forget(id);
  }
  if (kind === "message.purged") briefs.forgetMessage(id);
  if (kind === "document.purged") briefs.forgetDocument(id);
  if (kind === "session.purged") {
    briefs.forget(id);
    all.delete(id);
    checks.delete(id);
  }
  if (COUNTS.test(kind)) lookSoon();
  if (kind.startsWith("task.")) checkAgain();
});

/** Whoever only went to another window for a moment is not asked about. */
const A_WHILE = 30_000;
/** Unless something was in the way. Then that is what they went for, maybe. */
const A_MOMENT = 5_000;

/** Nobody tells Goober when somebody takes another branch, or updates a tool. */
const comesBack = () => {
  for (const handoff of all.values())
    handoff.changed(
      handoff.state().stage.is === "refused" ? A_MOMENT : A_WHILE,
    );
};
window.addEventListener("focus", comesBack);
document.addEventListener("visibilitychange", comesBack);

// The text that it begins with ------------------------------------------------------

/** So many of the last messages are looked through. */
const RECENT = 50;

/** An answer that ended before its end says half of something. */
const saysSomething = ({ body, state, note, kind }: Message): boolean =>
  note === null &&
  kind !== "decision" &&
  state === "complete" &&
  written(body).trim() !== "";

const briefFrom = ({ id, thread_id, agent_id, body }: Message): Brief => ({
  text: written(body),
  from: {
    message: id,
    thread: thread_id ?? undefined,
    agent: agent_id ?? undefined,
  },
  isChanged: false,
});

/**
 * What the agents have answered last, because that is where a conversation has
 * got to. What the user said last is often only "yes, do that". Without any
 * answer it is what the user said.
 */
async function lastSaid(
  session: string,
  thread?: string,
): Promise<Brief | undefined> {
  const { messages } = await call("message.list", {
    session_id: session,
    ...(thread !== undefined && { thread_id: thread }),
    limit: RECENT,
  });
  const some = messages.filter(saysSomething);
  const last =
    some.findLast(({ author }) => author === "agent") ??
    some.findLast(({ author }) => author === "user");
  return last && briefFrom(last);
}

/**
 * Begin with what was said last, or with nothing when nobody has said anything.
 * What the user has written stays.
 */
export async function beginWithLast(session: string): Promise<void> {
  if (isWritten(briefs.of(session))) return;
  const brief = await lastSaid(session);
  // They can have begun to write in the meantime.
  if (isWritten(briefs.of(session))) return;
  if (brief === undefined) briefs.change(session, { brief, writing: "" });
  else briefs.change(session, { brief, writing: undefined });
}

/** Begin with this message, unless that would write over the user's own text. */
export const beginWith = (message: Message): void =>
  take(message.session_id, briefFrom(message));

/**
 * The same with what was said last in a thread. With nothing in it that could be
 * handed off the page begins as it always does.
 */
export async function beginWithThread(
  session: string,
  thread: string,
): Promise<void> {
  const brief = await lastSaid(session, thread);
  if (brief !== undefined) take(session, brief);
}

/**
 * This is the text now, or it is offered when there is one that has to stay. They
 * have asked for it, so a document that they chose before doesn't go along.
 */
export function take(session: string, brief: Brief): void {
  const document = undefined;
  const kept = briefs.of(session);
  // What waits for a tool can come back, and all of it has to be here then.
  if (kept.waits !== undefined) briefs.change(session, { offered: brief });
  else if (isWritten(kept))
    briefs.change(session, { document, offered: brief });
  else briefs.change(session, { document, brief, writing: undefined });
}

/**
 * This plan document goes along in the version that the page shows then. Only a click
 * on that very document leads here: nothing chooses one by itself, not even when
 * there is only one.
 */
export const takeDocument = (session: string, document: string): void =>
  briefs.change(session, { document });

/** What the user had there before is there again, or nothing. */
export const leaveDocument = (session: string): void =>
  briefs.change(session, { document: undefined });
