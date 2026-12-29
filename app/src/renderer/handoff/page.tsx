// From a conversation to a coding tool at work, on one page: what it gets, where
// it works, and one button. It is a state of the plan tab, and the page stays when
// the tool has started, so that everybody can read what it was asked for.

import type { Session } from "@goober/protocol";
import { type ComponentProps, useEffect, useMemo, useRef } from "react";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { planIn, useTasks } from "../tasks/data/lists.ts";
import { lookNow } from "../tools/found.ts";
import { RUNNABLE } from "../tools/names.ts";
import { useHere } from "../workarea/plan/documents/data/documents.ts";
import { BackIcon } from "../workarea/plan/everything.tsx";
import type { HandoffStep } from "../workarea/plan/parts.ts";
import { Bar, type Doing } from "./bar.tsx";
import { CameFrom, Offered, Reading, Writing } from "./brief.tsx";
import { factsChanged } from "./changes.ts";
import { TaskCheck } from "./check.tsx";
import { doneWriting, isWritten, type Kept } from "./data/briefs.ts";
import { withText } from "./data/draft.ts";
import type { HandoffState } from "./data/handoff.ts";
import {
  beginWithLast,
  briefs,
  checkOf,
  handoffOf,
  noteSeen,
  reads,
  take,
  useCheck,
  useHandoff,
  useKept,
  useRead,
} from "./data/handoffs.ts";
import { type Piece, piecesOf } from "./data/pieces.ts";
import { isAllRead } from "./data/reads.ts";
import { OpenDecisions } from "./decisions.tsx";
import { useDraft } from "./draft.tsx";
import { Facts, ToolPicker } from "./facts.tsx";
import { SourcePicker } from "./source-picker.tsx";
import { TextSoFar, WholeText } from "./text.tsx";
import { useToolChoice } from "./tools.ts";
import { AFTER, handedOff, PAGE, pageTitle, TASKS, tasksIn } from "./words.ts";
import "../tasks/tasks.css";
import "./handoff.css";

type PanelProps = ComponentProps<HandoffStep["Panel"]>;

const NONE = { kind: "none" } as const;
const NO_PIECES: readonly Piece[] = [];

export function HandoffPage({ session, project, back }: PanelProps) {
  const { id } = session;
  const kept = useKept(id);
  const state = useHandoff(id);
  const check = useCheck(id, project.id);
  const choice = useToolChoice(project, kept.tool);
  const hasDocument = (useHere(project.id, id)?.length ?? 0) > 0;
  const { stage, shown } = state;
  const { brief, writing, tasks = NONE } = kept;
  const isWriting = writing !== undefined;
  const isStarted = stage.is === "started";
  /** Nothing on the page can be changed any more. */
  const isFixed = isStarted || stage.is === "starting" || stage.is === "lost";
  const isChecking = stage.is === "open_tasks";
  useEffect(() => noteSeen(id), [id]);
  const { hasOpen, problem, retry } = useBeginning(session, kept, isFixed);
  const draft = useDraft(session, project, kept, isFixed);

  const text = brief?.text;
  const wish = {
    from: brief?.from?.message,
    thread: brief?.from?.thread,
    tool: choice.tool,
    text,
    tasks,
  };
  const wished = JSON.stringify(wish);
  const isKnown = brief !== undefined || kept.isEmpty === true;
  // biome-ignore lint/correctness/useExhaustiveDependencies: `wished` is all of it.
  useEffect(() => {
    if (isWriting || !isKnown) handoffOf(id).rest();
    else handoffOf(id).want(wish);
  }, [id, wished, isWriting, isKnown]);
  useEffect(() => {
    if (!isChecking) return undefined;
    const it = checkOf(id, project.id);
    void it.look(choice.tool);
    return () => it.rest();
  }, [id, project.id, choice.tool, isChecking]);

  const change = (kept: Partial<Kept>) => briefs.change(id, kept);
  const edit = () => change({ writing: text ?? "" });
  const done = () => change(doneWriting(kept));
  const doing: Doing = {
    edit,
    look: () => {
      // What there is to choose from can be different as well.
      for (const tool of RUNNABLE) lookNow(tool);
      handoffOf(id).look();
    },
    takeTool: (tool) =>
      // The tasks were confirmed for one tool, and another one can't have that.
      change(
        tasks.kind === "confirmed" && tool !== choice.tool
          ? { tool, tasks: undefined, confirmedFor: choice.tool }
          : { tool },
      ),
    withoutThread: () => {
      if (brief?.from)
        change({
          brief: { ...brief, from: { ...brief.from, thread: undefined } },
        });
    },
    check: () => change({ tasks: undefined }),
    confirm: () =>
      void checkOf(id, project.id)
        .confirm()
        .then((confirmation_id) => {
          if (confirmation_id !== undefined)
            change({
              tasks: { kind: "confirmed", confirmation_id },
              confirmedFor: undefined,
            });
        }),
    withoutTasks: () => {
      if (stage.is !== "open_tasks") return;
      const task_ids = stage.open.map(({ task_id }) => task_id);
      change({
        tasks: { kind: "without_open", task_ids },
        // Now the text is all that there is.
        isEmpty: undefined,
      });
    },
  };

  const pieces = useMemo(
    () => (shown ? piecesOf(shown.text, shown.tasks.length) : NO_PIECES),
    [shown],
  );
  const read = useRead(id);
  const page = useKeyboardAfter(isWriting);
  const started = isStarted ? stage.run.tool : undefined;
  /** Without any on this Mac there is no name to talk about. */
  const tool = choice.isNone ? undefined : choice.tool;
  const isBackground = hasOpen === true && tasks.kind !== "without_open";
  const isAll = shown !== undefined && (stage.is === "ready" || isFixed);
  const isComing = stage.is === "asking" || stage.is === "idle";
  const isRefused = stage.is === "refused";
  /** The tasks are what it is about, and there is no text yet that has both. */
  const isBeside = isChecking || (isRefused && isBackground);
  const { news } = state;
  const { review } = check;
  const [taken, left] = isAll
    ? [shown.tasks.length, shown.tasks_left_out.length]
    : isRefused && tasks.kind === "confirmed" && review
      ? [review.tasks.length, review.left_out.length]
      : [0, 0];

  return (
    <div className="handoff" data-stage={stage.is} ref={page}>
      <header className="plan-header">
        <button type="button" className="plan-link plan-back" onClick={back}>
          <BackIcon />
          <span>{PAGE.back}</span>
        </button>
        <h2 tabIndex={-1}>{started ? handedOff(started) : pageTitle(tool)}</h2>
        <p className="plan-covers">
          {leadOf(state, isAll && !draft.instead, isWriting)}
        </p>
      </header>
      <div className="handoff-sides">
        {!isStarted && (
          <ToolPicker
            choice={choice}
            choose={isFixed ? undefined : doing.takeTool}
          />
        )}
        <div className="handoff-main">
          {!isFixed && <OpenDecisions session={session} tool={tool} />}
          {isChecking && !isWriting && (
            <TaskCheck
              state={check}
              noteSeen={(key) => checkOf(id, project.id).noteSeen(key)}
              leaveOut={(task, isOut) =>
                void checkOf(id, project.id).leaveOut(task, isOut)
              }
            />
          )}
          {problem !== undefined && (
            <div className="handoff-offered">
              <Problem>{problem}</Problem>
              <Button onClick={retry}>{PAGE.retry}</Button>
            </div>
          )}
          {!isFixed && !isWriting && (
            <SourcePicker
              session={session}
              project={project}
              brief={brief}
              chosen={kept.source}
              choose={(source) =>
                // From the conversation it begins again, unless the user has written
                // something. From elsewhere it is for that one to say what to take.
                change(
                  source === undefined && !isWritten(kept)
                    ? { source, brief: undefined, isEmpty: undefined }
                    : { source },
                )
              }
              take={(brief) => take(id, brief)}
            />
          )}
          {isWriting ? (
            <Writing
              title={isBackground ? TASKS.background : PAGE.field}
              text={writing}
              before={text}
              write={(writing) => change({ writing })}
              done={done}
              brief={brief}
              draft={draft.row}
            />
          ) : (
            <Reading
              title={
                isStarted ? AFTER.text : isBeside ? TASKS.background : PAGE.text
              }
              // The heading of the page says as much, where this is all of it.
              isNamed={!isStarted && (isBeside || isBackground)}
              from={
                brief &&
                !isFixed &&
                !draft.instead && (
                  <CameFrom
                    session={id}
                    brief={brief}
                    hasTasks={hasOpen === true}
                  />
                )
              }
              action={
                isFixed || problem !== undefined || draft.instead
                  ? undefined
                  : { label: editWord(isBackground, text), go: edit }
              }
            >
              {kept.offered && !isFixed && (
                <Offered
                  brief={brief}
                  choose={(isTaken) =>
                    change(
                      isTaken
                        ? withText(kept, kept.offered)
                        : { offered: undefined },
                    )
                  }
                />
              )}
              {draft.row}
              {draft.instead ? (
                draft.instead
              ) : isAll ? (
                <WholeText
                  pieces={pieces}
                  read={read}
                  noteRead={(parts) => reads.note(id, parts)}
                />
              ) : isBeside && text === undefined ? (
                <p className="task-soft">{TASKS.noBackground(hasDocument)}</p>
              ) : (
                <TextSoFar text={text ?? ""} isComing={isComing} />
              )}
            </Reading>
          )}
        </div>
        <Facts
          preview={isAll ? shown : undefined}
          isComing={isComing && !isWriting}
          changed={
            isAll && news?.is === "changed"
              ? factsChanged(news.before, shown)
              : undefined
          }
          project={project}
          tool={tool}
          tasks={
            taken + left > 0 ? (
              <>
                {tasksIn(taken, left)}{" "}
                {!isFixed && (
                  <button
                    type="button"
                    className="plan-link"
                    onClick={doing.check}
                  >
                    {TASKS.again}
                  </button>
                )}
              </>
            ) : undefined
          }
        />
      </div>
      <Bar
        session={session}
        project={project}
        state={state}
        check={check}
        choice={choice}
        confirmedFor={kept.confirmedFor}
        writing={
          isWriting
            ? { isEmpty: writing.trim() === "" && !isBackground, done }
            : undefined
        }
        waits={draft.waits}
        isRead={isAllRead(pieces, read)}
        doing={doing}
      />
    </div>
  );
}

/** What there is to see below. Nothing while that is about to be different. */
function leadOf(
  { stage: { is } }: HandoffState,
  isAll: boolean,
  isWriting: boolean,
): string {
  if (is === "started") return AFTER.lead;
  if (isWriting || is === "refused") return PAGE.leadSoFar;
  if (is === "open_tasks") return PAGE.leadOfTasks;
  return isAll ? PAGE.lead : "";
}

const editWord = (isBackground: boolean, text: string | undefined): string => {
  if (!isBackground) return PAGE.edit;
  return text === undefined ? TASKS.addBackground : PAGE.editBackground;
};

/** What it begins with, for a user who has not said or written anything here. */
function useBeginning(
  { id, project_id }: Session,
  { brief, writing, tasks, isEmpty }: Kept,
  isFixed: boolean,
) {
  const { problem, run } = useAction();
  const list = useTasks(project_id);
  const hasOpen = list && planIn(list, id).tasks.length > 0;
  const isNeeded =
    !isFixed &&
    hasOpen !== undefined &&
    brief === undefined &&
    writing === undefined &&
    isEmpty !== true;
  const begin = () =>
    void run(async () => {
      // With tasks the text is only the background, and nobody has asked for one.
      if (hasOpen && tasks?.kind !== "without_open")
        briefs.change(id, { isEmpty: true });
      else await beginWithLast(id);
    });
  // biome-ignore lint/correctness/useExhaustiveDependencies: `begin` is new each time.
  useEffect(() => {
    if (isNeeded) begin();
  }, [id, isNeeded]);
  return { hasOpen, problem, retry: begin };
}

/**
 * The field is gone once the user is done with it. The keyboard goes on at the
 * heading above the text that has come in its place.
 */
function useKeyboardAfter(isWriting: boolean) {
  const page = useRef<HTMLDivElement>(null);
  const was = useRef(isWriting);
  useEffect(() => {
    const isDone = was.current && !isWriting;
    was.current = isWriting;
    if (isDone && document.activeElement === document.body)
      page.current
        ?.querySelector<HTMLElement>("h3[tabindex]")
        ?.focus({ preventScroll: true });
  }, [isWriting]);
  return page;
}
