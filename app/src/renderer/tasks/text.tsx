// What a task says, who wrote that, and what it said before. Anybody can have
// written it, so no address in it can be clicked, and code is all that looks
// different. The one thing that opens is a file of the project that it names.

import type {
  StoredText,
  Task,
  TaskSource,
  TaskVersion,
} from "@goober/protocol";
import { type ReactNode, useEffect, useState } from "react";
import { Coded } from "../chat/text/text.tsx";
import { Name, plainName, plainSession } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { AfterReading } from "../reading/ask.tsx";
import { openMessage } from "../search/go.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { useThreads } from "../threads/data/threads.ts";
import { nameOfThread } from "../threads/names.tsx";
import { useRegistered } from "../workarea/plan/parts.ts";
import type { Words } from "./data/drafts.ts";
import { setOpened, useOpened } from "./data/opened.ts";
import { wordsOf } from "./data/writing.ts";
import { momentOf } from "./when.ts";
import { TASK } from "./words.ts";

/** Some lines that somebody wrote, with every line break where it was. */
export const Lines = ({ children }: { children: string }) => (
  <p className="task-text" dir="auto">
    <Coded files>{children}</Coded>
  </p>
);

export function Title({ of }: { of: StoredText }) {
  if (of === "purged") return <Name of={of} />;
  return (
    <bdi className="task-title">
      <Coded>{of.text}</Coded>
    </bdi>
  );
}

type Says = Pick<Task, "title" | "details" | "done_when">;

/** Below the title: all that there is. What nobody wrote is said to be missing. */
export function Rest({ of }: { of: Says }) {
  const { details, doneWhen } = wordsOf(of);
  return (
    <>
      {details !== "" && <Lines>{details}</Lines>}
      {doneWhen === "" ? (
        <p className="task-soft">{TASK.noDoneWhen}.</p>
      ) : (
        <div className="task-done-when">
          <p className="task-soft">{TASK.doneWhen}</p>
          <Lines>{doneWhen}</Lines>
        </div>
      )}
    </>
  );
}

/** What to look out for in it, before the user takes it for what it seems. */
export function Warnings({
  of: { has_hidden, same_title, similar_title },
}: {
  of: Pick<Task, "has_hidden" | "same_title" | "similar_title">;
}) {
  return (
    <>
      {has_hidden && <p className="task-soft">{TASK.hidden}</p>}
      {same_title.length > 0 && (
        <p className="task-soft">{TASK.sameTitle(same_title)}</p>
      )}
      {similar_title.length > 0 && (
        <p className="task-soft">{TASK.similarTitle(similar_title)}</p>
      )}
    </>
  );
}

/** A thread or the main line of a session, as part of a sentence. */
export function usePlace(session: string, thread: string | null): string {
  const it = useAll("sessions").get(session);
  const threads = useThreads(session)?.threads;
  const found = threads?.get(thread ?? "");
  if (threads && found) return nameOfThread(threads, found);
  return plainSession(it, "a session that isn't there any more");
}

/** Who wrote it, and the way to where. */
export function Source({ of }: { of: Task }) {
  const { session_id: session } = of;
  return (
    <p className="task-soft">
      {session === null ? (
        TASK.addedByYou
      ) : (
        <CameUp of={of} session={session} />
      )}{" "}
      <ToMessage of={of.source} />
      {of.after_reading && (
        <>
          {" "}
          <AfterReading />
        </>
      )}
    </p>
  );
}

/** The builds that were started with it, and the way to what each was given. */
export function AskedBefore({ of }: { of: Task }) {
  const { step } = useRegistered();
  return step?.OfTask && <step.OfTask task={of} />;
}

function CameUp({
  of: { source, thread_id },
  session,
}: {
  of: Task;
  session: string;
}): string {
  const agent = useAll("agents").get(source.agent_id ?? "");
  const place = usePlace(session, thread_id);
  const name = plainName(agent?.name, "an agent");
  if (source.kind === "user") return TASK.changedByYou(place);
  return source.kind === "draft"
    ? TASK.comparedBy(name, place)
    : TASK.suggestedBy(name, place);
}

/** Goes to the message, in whatever session it is. */
export function ToMessage({ of }: { of: TaskSource }): ReactNode {
  const { busy, problem, run } = useAction();
  const { message_id: id, message_purged } = of;
  if (message_purged) return TASK.messageGone;
  if (id === null) return null;
  if (problem !== undefined) return problem;
  return (
    <button
      type="button"
      className="plan-link"
      aria-disabled={busy || undefined}
      onClick={() =>
        void run(async () => {
          openMessage((await call("message.get", { id })).value);
        })
      }
    >
      {TASK.seeMessage}
    </button>
  );
}

// What it said before ---------------------------------------------------------------

const MOST_VERSIONS = 50;

/** Opens and closes what it said before, if it ever said something else. */
export function Before({
  task,
  name,
  edit,
}: {
  task: Task;
  /** Of what is opened with it. Each place where a task is has its own. */
  name: string;
  edit?: ((words: Words) => void) | undefined;
}) {
  const isOpened = useOpened(name);
  if (task.revision === 1) return null;
  return (
    <>
      <p className="task-soft">
        <button
          type="button"
          className="plan-link"
          aria-expanded={isOpened}
          onClick={() => setOpened(name, !isOpened)}
        >
          {TASK.before}
        </button>
      </p>
      {isOpened && <Versions task={task} edit={edit} />}
    </>
  );
}

/**
 * The latest first, without the one that counts now. With `edit` the user can
 * go on from one of them, and nothing of it is saved until they have seen it.
 */
export function Versions({
  task: { id, revision },
  edit,
}: {
  task: Task;
  edit: ((words: Words) => void) | undefined;
}) {
  const [versions, setVersions] = useState<readonly TaskVersion[]>();
  const { problem, run } = useAction();
  // biome-ignore lint/correctness/useExhaustiveDependencies: `run` is new each time.
  useEffect(() => {
    let isWanted = true;
    void run(async () => {
      const { items } = await call("tasks.versions", {
        task_id: id,
        limit: MOST_VERSIONS,
      });
      if (isWanted)
        setVersions(items.filter((version) => version.revision < revision));
    });
    return () => {
      isWanted = false;
    };
  }, [id, revision]);
  if (problem !== undefined) return <Problem>{problem}</Problem>;
  return (
    <ol className="task-versions">
      {versions?.map((version) => (
        <li key={version.revision}>
          <Author of={version} />
          <Title of={version.title} />
          <Rest of={version} />
          {edit && version.title !== "purged" && (
            <Button weight="quiet" onClick={() => edit(wordsOf(version))}>
              {TASK.writeAgain}
            </Button>
          )}
        </li>
      ))}
    </ol>
  );
}

function Author({ of: { source, created_at } }: { of: TaskVersion }) {
  const agent = useAll("agents").get(source.agent_id ?? "");
  const name =
    source.kind === "user" ? TASK.you : plainName(agent?.name, "An agent");
  return (
    <p className="task-soft">
      {TASK.by(name, momentOf(created_at, Date.now()))}.{" "}
      <ToMessage of={source} />
    </p>
  );
}
