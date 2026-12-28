// What is not to be done any more: what the user marked as done, and what is off
// the list. It is closed until somebody looks for it, so that what is left to do
// is what one sees.

import type { PastState, Project, Task } from "@goober/protocol";
import { type ReactNode, useId, useRef } from "react";
import { plainSession } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { announce } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { DownIcon } from "../shell/icons.tsx";
import { change, type Reach, useOver, usePast } from "./data/lists.ts";
import { setOpened, useOpened } from "./data/opened.ts";
import { wordsOf } from "./data/writing.ts";
import { focusNext, rootOf } from "./focus.ts";
import { Head, reopen, walk } from "./row.tsx";
import { AskedBefore, Rest, Source, Versions, Warnings } from "./text.tsx";
import { Trouble, useDoing } from "./trouble.tsx";
import { momentOf } from "./when.ts";
import { DONE, FORM, OFF, TASK } from "./words.ts";

interface PastProps {
  project: Project;
  /** Those of one plan, or of all of them. */
  reach: Reach;
  /** In whose tab this is. Undefined in the list of everything. */
  tab: string | undefined;
  /** Otherwise nothing can come back to the list. */
  isOpen: boolean;
}

export function Past(props: PastProps) {
  const over = useOver(props.project.id, props.reach);
  if (over === undefined) return null;
  return (
    <>
      {over.done > 0 && (
        <Group {...props} state="done" title={DONE.title} count={over.done} />
      )}
      {over.dropped > 0 && (
        <Group
          {...props}
          state="dropped"
          title={OFF.title}
          why={OFF.why}
          count={over.dropped}
        />
      )}
    </>
  );
}

function Group({
  state,
  title,
  why,
  count,
  ...props
}: PastProps & {
  state: PastState;
  title: string;
  why?: string;
  count: number;
}) {
  const { project, reach } = props;
  return (
    <Fold
      name={`${state}/${project.id}/${reach ?? "none"}`}
      state={state}
      title={title}
      why={why}
      count={count}
    >
      <List {...props} state={state} />
    </Fold>
  );
}

/** Something of the plan that is over, under its heading. */
export function Fold({
  name,
  state,
  title,
  why,
  count,
  children,
}: {
  /** By this it is known whether it was opened. */
  name: string;
  state: PastState;
  title: string;
  why?: string | undefined;
  count: number;
  children: ReactNode;
}) {
  const id = useId();
  const isOpened = useOpened(name);
  return (
    <section className="tasks-more" data-past={state} aria-labelledby={id}>
      <h4 id={id}>
        <button
          type="button"
          className="task-open tasks-fold"
          aria-expanded={isOpened}
          onClick={() => setOpened(name, !isOpened)}
          onKeyDown={walk}
        >
          <DownIcon />
          {title}{" "}
          <span className="plan-count">{count.toLocaleString("en")}</span>
        </button>
      </h4>
      {isOpened && (
        <>
          {why && <p className="tasks-note">{why}</p>}
          {children}
        </>
      )}
    </section>
  );
}

function List({ state, ...props }: PastProps & { state: PastState }) {
  const { past, more } = usePast(props.project.id, props.reach, state);
  if (past === undefined) return <p className="tasks-note">{TASK.looking}</p>;
  return (
    <>
      <ul className="tasks">
        {past.tasks.map((task) => (
          <PastRow key={task.id} task={task} {...props} />
        ))}
      </ul>
      {past.hasMore && (
        <Button weight="quiet" onClick={more}>
          {DONE.more}
        </Button>
      )}
    </>
  );
}

function PastRow({
  task,
  project,
  reach,
  tab,
  isOpen,
}: PastProps & { task: Task }) {
  const { id, state, done_at, plan_session_id: plan } = task;
  const body = useId();
  const row = useRef<HTMLLIElement>(null);
  const doing = useDoing(project);
  const isOpened = useOpened(id);
  const session = useAll("sessions").get(plan ?? "");
  const isDone = state === "done";
  // Nothing can go into the plan of a session that is closed.
  const canReturn =
    isOpen && (plan === null || session?.state === "open") && canBeAdded(task);
  const comeBack = async () => {
    const root = rootOf(row.current);
    const next = focusNext(root, id);
    const isBack = await doing.run(
      () => (isDone ? reopen(task) : addAgain(task)),
      isDone ? "" : FORM.notAdded,
    );
    if (isBack && isDone) next();
  };
  return (
    <li ref={row} className="task" data-task={id} data-state={state}>
      <div className="task-line">
        <Head task={task} body={body} isOpened={isOpened} onKeyDown={walk} />
        {canReturn && (
          <div className="task-actions">
            <Button
              weight="quiet"
              busy={doing.busy}
              onClick={() => void comeBack()}
            >
              {isDone ? TASK.openAgain : OFF.add}
            </Button>
          </div>
        )}
        {done_at !== null && (
          <span className="task-state">
            {TASK.markedDone(momentOf(done_at, Date.now()))}
          </span>
        )}
      </div>
      {reach === "all" && plan !== null && (
        <p className="task-notes dotted">
          <span>{TASK.inPlanOf(plainSession(session))}</span>
        </p>
      )}
      <Trouble of={doing.failed} project={project} session={tab} />
      {isOpened && (
        <div className="task-body" id={body}>
          <Rest of={task} />
          <Warnings of={task} />
          <Source of={task} />
          <AskedBefore of={task} />
          {task.revision > 1 && (
            <>
              <p className="task-soft">{TASK.before}</p>
              <Versions task={task} edit={undefined} />
            </>
          )}
        </div>
      )}
    </li>
  );
}

/** Why a task should go is nothing to do, and a deleted text is nothing at all. */
const canBeAdded = ({ title, suggestion }: Task): boolean =>
  title !== "purged" && suggestion?.kind !== "drop";

/** The engine has no way back for one that was dropped, so it is a new one. */
async function addAgain(task: Task): Promise<void> {
  const { project_id, plan_session_id } = task;
  const { title, details, doneWhen: done_when } = wordsOf(task);
  const { number } = await change(project_id, () =>
    call("tasks.add", {
      project_id,
      ...(plan_session_id === null ? {} : { session_id: plan_session_id }),
      title,
      details,
      done_when,
    }),
  );
  announce(OFF.isAdded(number));
}
