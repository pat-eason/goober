// From a conversation to a coding tool at work, on one page: what it gets, where
// it works, and one button. It is a state of the plan tab, and the page stays when
// the tool has started, so that everybody can read what it was asked for.

import type { Session } from "@goober/protocol";
import { type ComponentProps, useEffect, useRef } from "react";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { planIn, useTasks } from "../tasks/data/lists.ts";
import { lookNow } from "../tools/found.ts";
import { RUNNABLE } from "../tools/names.ts";
import { useHere } from "../workarea/plan/documents/data/documents.ts";
import { writeIn } from "../workarea/plan/documents/write-in.ts";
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
  leaveDocument,
  noteSeen,
  reads,
  take,
  useCheck,
  useHandoff,
  useKept,
  useRead,
} from "./data/handoffs.ts";
import { returnedIn, type Sends, useSends, waitingIn } from "./data/sends.ts";
import { OpenDecisions } from "./decisions.tsx";
import {
  AboutDocument,
  NewInDocument,
  UseDocument,
  useChecked,
} from "./document.tsx";
import { Place, useDraft } from "./draft.tsx";
import { Facts, ToolPicker } from "./facts.tsx";
import { SourcePicker } from "./source-picker.tsx";
import { TextSoFar, WholeText } from "./text.tsx";
import { useToolChoice } from "./tools.ts";
import { useKeyboardAcross, WaitingPage } from "./waiting.tsx";
import {
  AFTER,
  DOCUMENT,
  handedOff,
  onlyTasks,
  PAGE,
  pageTitle,
  TASKS,
  tasksIn,
} from "./words.ts";
import "../tasks/tasks.css";
import "./handoff.css";

type PanelProps = ComponentProps<HandoffStep["Panel"]>;

const NONE = { kind: "none" } as const;

export function HandoffPage(props: PanelProps) {
  const { id } = props.session;
  const sends = useSends(id);
  const waiting = waitingIn(sends);
  useKeyboardAcross(waiting !== undefined);
  return waiting === undefined ? (
    <ToHandOff {...props} sends={sends} />
  ) : (
    <WaitingPage key={waiting.send.id} {...props} of={waiting} />
  );
}

function ToHandOff({
  session,
  project,
  back,
  sends,
}: PanelProps & {
  /** Undefined until it is known that none of them waits. */
  sends: Sends | undefined;
}) {
  const { id } = session;
  const kept = useKept(id);
  const returned = returnedIn(sends, kept.waits)?.send;
  const state = useHandoff(id);
  const check = useCheck(id, project.id);
  const choice = useToolChoice(project, kept.tool);
  const documents = (useHere(project.id, id) ?? []).filter(
    ({ bytes }) => bytes > 0,
  );
  const { stage, shown } = state;
  const { brief, writing, document, tasks = NONE } = kept;
  const hasDocument = document !== undefined;
  // What the user has begun to write is there again without the document.
  const isWriting = writing !== undefined && !hasDocument;
  const isStarted = stage.is === "started";
  /** Nothing on the page can be changed any more. */
  const isFixed = isStarted || stage.is === "starting" || stage.is === "lost";
  const isChecking = stage.is === "open_tasks";
  useEffect(() => noteSeen(id), [id]);
  const { hasOpen, problem, retry } = useBeginning(session, kept, isFixed);

  const text = hasDocument ? undefined : brief?.text;
  const isBackground = hasOpen === true && tasks.kind !== "without_open";
  const change = (kept: Partial<Kept>) => briefs.change(id, kept);
  const edit = () => change({ writing: text ?? "" });
  const draft = useDraft(session, project, kept, {
    isFixed,
    isBackground,
    beside: {
      first: documents.length > 0 && (
        <UseDocument session={id} documents={documents} />
      ),
      last: isBackground && text === undefined && !isWriting && (
        <Button onClick={edit}>{TASKS.ownBackground}</Button>
      ),
    },
  });
  const from = hasDocument ? undefined : brief?.from;
  const wish = {
    from: from?.message,
    thread: from?.thread,
    tool: choice.tool,
    document,
    text,
    tasks,
  };
  const wished = JSON.stringify(wish);
  const isKnown =
    sends !== undefined &&
    (hasDocument || brief !== undefined || kept.isEmpty === true);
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

  const done = () => change(doneWriting(kept));
  const doing: Doing = {
    edit,
    editDocument: () => {
      if (hasDocument)
        writeIn(id, document).catch((error) => toast({ text: explain(error) }));
    },
    withoutDocument: () => leaveDocument(id),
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

  const checked = useChecked(shown);
  const read = useRead(id);
  const seeing = {
    read,
    noteRead: (parts: readonly string[]) => reads.note(id, parts),
  };
  const page = useKeyboardAfter(isWriting);
  const started = isStarted ? stage.run.tool : undefined;
  /** Without any on this Mac there is no name to talk about. */
  const tool = choice.isNone ? undefined : choice.tool;
  const isAll = shown !== undefined && (stage.is === "ready" || isFixed);
  const isComing = stage.is === "asking" || stage.is === "idle";
  const isRefused = stage.is === "refused";
  /** The tasks are what it is about, and there is no text yet that has both. */
  const isBeside = isChecking || (isRefused && isBackground);
  const isWithout =
    isBackground && text === undefined && !hasDocument && !isFixed;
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
                hasDocument ? (
                  <AboutDocument
                    id={document}
                    changes={isAll ? (shown.document ?? undefined) : undefined}
                    leave={isFixed ? undefined : doing.withoutDocument}
                    {...seeing}
                  />
                ) : (
                  brief &&
                  !isFixed &&
                  !draft.instead && (
                    <CameFrom
                      session={id}
                      brief={brief}
                      hasTasks={hasOpen === true}
                    />
                  )
                )
              }
              action={
                isFixed || problem !== undefined || draft.instead
                  ? undefined
                  : hasDocument
                    ? { label: DOCUMENT.edit, go: doing.editDocument }
                    : text === undefined && isBackground
                      ? undefined
                      : {
                          label: isBackground ? PAGE.editBackground : PAGE.edit,
                          go: edit,
                        }
              }
            >
              {kept.offered && !isFixed && (
                <Offered
                  brief={brief}
                  choose={(isTaken) =>
                    change(
                      isTaken
                        ? {
                            ...withText(kept, kept.offered),
                            document: undefined,
                          }
                        : { offered: undefined },
                    )
                  }
                />
              )}
              {isWithout && !draft.instead && (
                <p className="task-soft">
                  {isBeside
                    ? TASKS.noBackground(documents.length)
                    : onlyTasks(documents.length)}
                </p>
              )}
              {draft.row}
              {draft.instead ? (
                draft.instead
              ) : isAll ? (
                <>
                  <NewInDocument boxes={checked.boxes} {...seeing} />
                  {isStarted ? (
                    <WholeText pieces={checked.pieces} />
                  ) : (
                    <WholeText pieces={checked.pieces} {...seeing} />
                  )}
                </>
              ) : hasDocument ? (
                isComing && <Place />
              ) : (
                !(isWithout && isBeside) && (
                  <TextSoFar text={text ?? ""} isComing={isComing} />
                )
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
        isRead={checked.isRead(read)}
        returned={returned}
        doing={doing}
      />
    </div>
  );
}

/** What there is to see below. Nothing while that is about to be different. */
function leadOf(
  { stage }: HandoffState,
  isAll: boolean,
  isWriting: boolean,
): string {
  const { is } = stage;
  if (stage.is === "started")
    return stage.sentAt === undefined ? AFTER.lead : AFTER.leadSent;
  if (isWriting || is === "refused") return PAGE.leadSoFar;
  if (is === "open_tasks") return PAGE.leadOfTasks;
  return isAll ? PAGE.lead : "";
}

/** What it begins with, for a user who has not said or written anything here. */
function useBeginning(
  { id, project_id }: Session,
  { brief, writing, document, tasks, isEmpty }: Kept,
  isFixed: boolean,
) {
  const { problem, run } = useAction();
  const list = useTasks(project_id);
  const hasOpen = list && planIn(list, id).tasks.length > 0;
  const isNeeded =
    !isFixed &&
    hasOpen !== undefined &&
    document === undefined &&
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
