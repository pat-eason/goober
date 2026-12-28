// What a message shows in place of the list of tasks at its end: one line that
// says how many there are, and below it the suggestions themselves once somebody
// opens it. The message stays the first thing, also with several like it in a row.
//
// Only what the engine took for a list is shown like this. It never does for a
// text of the user, whatever is in it.

import type {
  Message,
  Project,
  Session,
  SuggestedTask,
  Task,
  TaskBlock,
} from "@goober/protocol";
import { type ReactNode, useEffect, useId, useMemo, useState } from "react";
import { Markdown } from "../chat/text/markdown.ts";
import { Coded, Plain, Text } from "../chat/text/text.tsx";
import { Skeleton } from "../chat/thinking.tsx";
import { plainName, written } from "../identifiers/names.tsx";
import { useOne } from "../nav/data/workspace.ts";
import { DownIcon } from "../shell/icons.tsx";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { openPlan } from "../workarea/plan/open.ts";
import { part, useBlock, useNotTaken } from "./data/blocks.ts";
import { useTask, useTasks } from "./data/lists.ts";
import { setOpened, useOpened } from "./data/opened.ts";
import { SuggestionCard } from "./suggestion.tsx";
import { Title } from "./text.tsx";
import { Trouble, useDoing } from "./trouble.tsx";
import { SkipAll } from "./waiting.tsx";
import { momentOf } from "./when.ts";
import { ASIDE, numberOf, SUGGESTION, TASK } from "./words.ts";
import "./tasks.css";

/** The engine tells what came of a list a moment after its message has ended. */
const SETTLES_MS = 1_500;

export function MessageWithTasks({
  message,
  text,
  made,
  children,
}: {
  message: Message;
  /** With what has come of it since. */
  text: string;
  /** What it has made besides. Its words stand before that. */
  made: ReactNode;
  /** All of the text, for when there is no list in it. */
  children: ReactNode;
}): ReactNode {
  const block = useBlock(message);
  const notTaken = useNotTaken(message);
  const session = useOne("sessions", message.session_id);
  const project = useOne("projects", session?.project_id ?? "");
  const agent = useOne("agents", message.agent_id ?? "");
  const isComing = useIsComing(message) && project?.tasks_suggest === true;
  const parted = block || isComing ? part(text) : undefined;
  const before = parted?.before;
  const blocks = useMemo(
    () =>
      before === undefined
        ? undefined
        : new Markdown().append(before).end().blocks,
    [before],
  );
  if (notTaken !== undefined)
    return (
      <>
        {children}
        {made}
        <p className="under-line task-soft">{notTaken}</p>
      </>
    );
  if (!project || !session || (!block && !parted))
    return (
      <>
        {children}
        {made}
      </>
    );
  const name = plainName(agent?.name, "An agent");
  return (
    <>
      {blocks === undefined
        ? children
        : blocks.length > 0 && <Text blocks={blocks} />}
      {made}
      {block ? (
        <Suggestions
          block={block}
          list={parted?.list}
          name={name}
          project={project}
          session={session}
        />
      ) : (
        <div className="under-coming task-soft">
          <p>{SUGGESTION.isComing(name)}</p>
          <Skeleton lines={2} />
        </div>
      )}
    </>
  );
}

/** While it is being written, and until the engine has had the time to read it. */
export function useIsComing({ state, end }: Message): boolean {
  const isStreaming = state === "streaming";
  const [isSettled, setSettled] = useState(!isStreaming);
  useEffect(() => {
    if (isStreaming || isSettled) return;
    const timer = setTimeout(() => setSettled(true), SETTLES_MS);
    return () => clearTimeout(timer);
  }, [isStreaming, isSettled]);
  // No list is taken from a message that broke off.
  return !isSettled && end === null;
}

function Suggestions({
  block: { message_id, tasks, counts },
  list,
  name,
  project,
  session,
}: {
  block: TaskBlock;
  /** As the agent wrote it. */
  list: string | undefined;
  name: string;
  project: Project;
  session: Session;
}) {
  const now = useTasks(project.id);
  const doing = useDoing(project);
  const isOpened = useOpened(`under/${message_id}`);
  const id = useId();
  if (now === undefined) return null;
  const waiting = tasks.flatMap(
    (each) => now.suggestions.find(({ id }) => id === each.id) ?? [],
  );
  const isOpen = session.state === "open" && project.state === "open";
  const isSome = tasks.length > 0;
  if (!isSome && counts.repeated + counts.skipped + counts.over === 0)
    return null;
  return (
    <div className="under">
      <div className="under-line">
        <button
          type="button"
          className="under-open"
          data-suggestions=""
          aria-expanded={isOpened}
          aria-controls={isOpened ? id : undefined}
          onClick={() => setOpened(`under/${message_id}`, !isOpened)}
        >
          <KindIcon kind="plan" />
          <span className="under-what">
            {isSome
              ? waiting.length === tasks.length
                ? SUGGESTION.suggests(name, tasks.length)
                : SUGGESTION.suggested(name, tasks.length, waiting.length)
              : counts.repeated > 0
                ? SUGGESTION.nothingNew(name)
                : SUGGESTION.notTaken(name)}
          </span>
          {!isOpened && <Titles of={waiting} />}
          <DownIcon />
        </button>
        {isOpen && (isOpened ? waiting.length > 1 : waiting.length > 0) && (
          <div className="under-actions" data-stays={isOpened || undefined}>
            <SkipAll suggestions={waiting} project={project} doing={doing} />
          </div>
        )}
      </div>
      <Trouble of={doing.failed} project={project} session={session.id} />
      {isOpened && (
        <div className="under-body" id={id}>
          {isSome && (
            <ul className="suggestions">
              {tasks.map((each) => {
                const task = waiting.find(({ id }) => id === each.id);
                return task ? (
                  <SuggestionCard
                    key={each.id}
                    task={task}
                    all={now.tasks}
                    project={project}
                    tab={session.id}
                    isOpen={isOpen}
                    isUnder
                  />
                ) : (
                  <Answered key={each.id} of={each} />
                );
              })}
            </ul>
          )}
          <Below
            counts={counts}
            list={list}
            message={message_id}
            {...(waiting.length < tasks.length ? { plan: session.id } : {})}
          />
        </div>
      )}
    </div>
  );
}

/** For somebody who reads past it, on the same line as long as there is room. */
const Titles = ({ of }: { of: readonly Task[] }) => (
  <span className="under-titles">
    {of.map(({ id, title }) => (
      <bdi key={id}>
        <Coded>{written(title)}</Coded>
      </bdi>
    ))}
  </span>
);

/** What became of it, where it was. */
function Answered({ of }: { of: SuggestedTask }) {
  const task = useTask(of.id);
  if (task === undefined) return null;
  const { state, done_at, set_aside } = task;
  const words = {
    suggested: "",
    open: set_aside ? ASIDE.title : SUGGESTION.onTheList,
    asked: TASK.asked,
    done: TASK.markedDone(momentOf(done_at ?? 0, Date.now())),
    dropped: SUGGESTION.offTheList,
  };
  return (
    <li className="suggestion suggestion-answered" data-state={state}>
      <p className="suggestion-title">
        <Title of={task.title} />{" "}
        <span className="task-number">{numberOf(task.number)}</span>
      </p>
      <span className="task-soft">{words[state]}</span>
    </li>
  );
}

/**
 * What was no suggestion, and the list itself. It was taken from the message to be
 * shown like this, so whoever wants to see it can.
 */
function Below({
  counts: { repeated, skipped, over },
  list,
  message,
  plan,
}: {
  counts: TaskBlock["counts"];
  list: string | undefined;
  message: string;
  /** Where the tasks are, once there is one. */
  plan?: string;
}) {
  const opens = `written/${message}`;
  const isOpened = useOpened(opens);
  return (
    <div className="under-rest task-soft">
      {repeated > 0 && <p>{SUGGESTION.repeated(repeated)}</p>}
      {skipped > 0 && <p>{SUGGESTION.unread(skipped)}</p>}
      {over > 0 && <p>{SUGGESTION.noRoom(over)}</p>}
      <div className="under-ways">
        {plan !== undefined && (
          <button
            type="button"
            className="plan-link"
            onClick={() => openPlan(plan, "page")}
          >
            {SUGGESTION.toPlan}
          </button>
        )}
        {list && (
          <button
            type="button"
            className="plan-link"
            aria-expanded={isOpened}
            onClick={() => setOpened(opens, !isOpened)}
          >
            {SUGGESTION.asWritten}
          </button>
        )}
      </div>
      {isOpened && list && (
        <p className="task-text" dir="auto">
          <Plain>{list}</Plain>
        </p>
      )}
    </div>
  );
}
