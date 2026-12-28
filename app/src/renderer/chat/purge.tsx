// Deleting what was said, for good. One dialog for a message, a session and
// whatever else can be deleted like this. It has up to two steps:
//
// 1. What goes and what stays, and a yes.
// 2. If other texts were made from it, such as the recap of a thread: which
//    they are, as the engine has found them, and a yes to delete those too.
//    Without any it is over after the first step, unless a file still has some
//    of the text.

import type { ChatPurge, TextCopy } from "@goober/protocol";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { plainSession } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { Deleted, OUT_OF_REACH } from "../settings/parts/delete-text.tsx";
import {
  announce,
  forgetMessages,
  keepFocus,
} from "../settings/parts/messages.ts";
import {
  About,
  Button,
  Problem,
  Row,
  useAction,
} from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { OfMessage, OfSession, useTaskCounts } from "../tasks/deleted.tsx";
import { DELETED } from "../tasks/words.ts";

/** What can be made from a conversation and repeat it. One, and several. */
const COPIES: Record<string, readonly [string, string]> = {
  merge: [
    "recap that a thread came back with",
    "recaps that threads came back with",
  ],
  handoff: [
    "note that a session starts with",
    "notes that sessions start with",
  ],
  brief: ["instruction to a coding run", "instructions to coding runs"],
  thread: [
    "thread, with everything said in it",
    "threads, with everything said in them",
  ],
  task: DELETED.copies,
  decided: ["decision that you made", "decisions that you made"],
  undecided: [
    "question that is open again or dropped",
    "questions that are open again or dropped",
  ],
  decision: [
    "message that told agents of a decision",
    "messages that told agents of decisions",
  ],
  document: ["plan document", "plan documents"],
  comment: ["comment on a change", "comments on a change"],
};
const OTHER = ["other text", "other texts"] as const;

/** The engine keeps these, whatever it is asked. */
const STAYS = ["brief", "thread", "document", "comment"];
const canGo = ({ kind }: TextCopy) => !STAYS.includes(kind);

/** How many there are of each kind, and in which session if it is another. */
function Copies({ of, session }: { of: readonly TextCopy[]; session: string }) {
  const sessions = useAll("sessions");
  const groups = Map.groupBy(of, ({ kind, session_id }) =>
    [Object.hasOwn(COPIES, kind) ? kind : "", session_id ?? ""].join("/"),
  );
  return (
    <ul className="kept">
      {[...groups].map(([key, { length }]) => {
        const [kind = "", where = ""] = key.split("/");
        const [one, several] = COPIES[kind] ?? OTHER;
        const other = where !== "" && where !== session;
        const name = plainSession(sessions.get(where), "an untitled session");
        return (
          <li key={key}>
            {length} {length === 1 ? one : several}
            {other && `, in ${name}`}
          </li>
        );
      })}
    </ul>
  );
}

export function PurgeDialog({
  of,
  what,
  title,
  action,
  gone = false,
  session,
  done,
  purge,
  close,
  children,
}: {
  /** What is deleted, and its id. */
  of: "message" | "session";
  what: string;
  /** The first question, and the button that says yes to it. */
  title: string;
  action: string;
  /** It is deleted already, so begin with what was made from it. */
  gone?: boolean;
  /** The session that it is in. */
  session: string;
  /** What is deleted then, in a sentence. */
  done: string;
  /** With `copies`, the messages that were made from it go as well. */
  purge: (copies: boolean) => Promise<ChatPurge>;
  close: () => void;
  /** What goes and what stays. */
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const calm = useRef<HTMLButtonElement>(null);
  const [result, setResult] = useState<ChatPurge>();
  const { busy, problem, run } = useAction();
  const tasks = useTaskCounts(of, what, session);
  const id = useId();
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
  }, []);
  // Enter should not delete anything by itself, in either step.
  // biome-ignore lint/correctness/useExhaustiveDependencies: with each step.
  useEffect(() => calm.current?.focus(), [result]);

  const job = async (copies: boolean) => {
    const result = await purge(copies);
    // A message can still name what is gone now.
    forgetMessages();
    const isOver = result.finished && result.copies.length === 0;
    if (isOver && (copies || !gone)) {
      dialog.current?.close();
      announce(done);
    } else setResult(result);
  };
  // Deleting it again changes nothing, and tells what is left.
  // biome-ignore lint/correctness/useExhaustiveDependencies: once.
  useEffect(() => {
    if (gone) void run(() => job(false));
  }, []);
  const isFirst = result === undefined && !gone;
  const copies = result?.copies ?? [];
  const going = copies.filter(canGo);
  const staying = copies.filter((copy) => !canGo(copy));
  return (
    <dialog
      ref={dialog}
      className="dialog"
      aria-labelledby={id}
      onClose={() => {
        close();
        keepFocus();
      }}
    >
      {isFirst && (
        <>
          <h2 id={id}>{title}</h2>
          {children}
          {tasks.counts &&
            (of === "message" ? (
              <OfMessage counts={tasks.counts} />
            ) : (
              <OfSession counts={tasks.counts} />
            ))}
          <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
        </>
      )}
      {gone && result === undefined && <h2 id={id}>What was made from it</h2>}
      {result && (
        <>
          <h2 id={id}>
            {going.length > 0 ? "Delete what was made from it too?" : "Deleted"}
          </h2>
          <Deleted result={result} again={() => job(false)}>
            {done}
          </Deleted>
          {copies.length === 0 && (
            <p>Goober knows of no other text that was made from it.</p>
          )}
          {going.length > 0 && (
            <div>
              <p>
                These were made from it and can repeat it. They are still here:
              </p>
              <Copies of={going} session={session} />
            </div>
          )}
          {staying.length > 0 && (
            <div>
              <p>These can repeat it as well, and stay:</p>
              <Copies of={staying} session={session} />
              {staying.some(({ kind }) => kind === "brief") && (
                <p className="note">
                  Instructions are the record of what a coding run was asked to
                  do, so Goober keeps them.
                </p>
              )}
            </div>
          )}
          {going.length > 0 && <p className="soft">This can't be undone.</p>}
        </>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
      <div className="buttons">
        {(isFirst || going.length > 0) && (
          <Button
            // Another button, so that a second click does not say yes to it.
            key={isFirst ? "first" : "copies"}
            weight="main"
            // What becomes of tasks can still be on its way to the page.
            busy={busy || (isFirst && tasks.isAsking)}
            onClick={({ detail }) => {
              if (detail <= 1) void run(() => job(!isFirst));
            }}
          >
            {isFirst ? action : "Delete these too"}
          </Button>
        )}
        <Button
          ref={calm}
          weight="quiet"
          onClick={() => dialog.current?.close()}
        >
          {isFirst ? "Cancel" : going.length > 0 ? "Keep them" : "Close"}
        </Button>
      </div>
    </dialog>
  );
}

/** Of one message. */
export function PurgeMessage({
  id,
  session,
  gone = false,
  close,
}: {
  id: string;
  session: string;
  gone?: boolean;
  close: () => void;
}) {
  return (
    <PurgeDialog
      of="message"
      what={id}
      gone={gone}
      title="Delete what this message says?"
      action="Delete it for good"
      session={session}
      done="What this message said is deleted for good."
      purge={async (copies) =>
        (await call("message.purge", { id, copies })).value
      }
      close={close}
    >
      <p>
        What goes: the text of this message, here and in every thread that
        begins with it. Agents see a placeholder in its place from now on.
      </p>
      <p>
        What stays: that there was a message, who wrote it, when, and what it
        cost, and what others said about it. If something was made from it, such
        as a recap, Goober shows you what, and asks about that next.
      </p>
    </PurgeDialog>
  );
}

/** Of everything in a session, with its threads and their titles. */
export function PurgeSession({ id, name }: { id: string; name: string }) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Row end={<Button onClick={() => setAsking(true)}>Delete</Button>}>
        <About
          name="Delete everything said here"
          note="For good, with its threads and all titles. The session itself stays."
        />
      </Row>
      {asking && (
        <PurgeDialog
          of="session"
          what={id}
          title={`Delete everything said in ${name}?`}
          action="Delete it all for good"
          session={id}
          done="Everything said in this session is deleted for good, with its title and those of its threads."
          purge={async (copies) =>
            (await call("session.purge", { id, copies })).value
          }
          close={() => setAsking(false)}
        >
          <p>
            What goes: the text of every message in this session and its
            threads, their titles, and what you were still writing here. Agents
            see placeholders from now on.
          </p>
          <p>
            What stays: the session itself, with who wrote when and what it
            cost, and what you say about yourself in Settings. If something was
            made from this session, such as a note that another one starts with,
            Goober shows you what, and asks about that next.
          </p>
        </PurgeDialog>
      )}
    </>
  );
}
