// The tasks of one plan: what is to be done, in its order, then what the user
// adds, and below that what waits for a word about it and what is over.

import type { Project, Session, Task } from "@goober/protocol";
import { useId, useRef } from "react";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button, PlusIcon } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import type { PlanPartProps } from "../workarea/plan/parts.ts";
import { Compare } from "./check.tsx";
import {
  change,
  type InPlan,
  type Plan,
  planIn,
  useTasks,
} from "./data/lists.ts";
import { move } from "./data/move.ts";
import { useOpened } from "./data/opened.ts";
import { useDrafts } from "./data/writing.ts";
import { type Held, useDrag } from "./drag.tsx";
import { focusNext, focusSuggestions, rootOf } from "./focus.ts";
import { beginNew, NewForm, StrayForm } from "./form.tsx";
import { Past } from "./past.tsx";
import { Head, TaskRow, walk } from "./row.tsx";
import { Rest, Source } from "./text.tsx";
import { Trouble, useDoing } from "./trouble.tsx";
import { Waiting } from "./waiting.tsx";
import { ASIDE, SUGGESTION, TASK } from "./words.ts";
import "./tasks.css";

/** Beside the heading. In an empty plan the form itself is on the page. */
export function AddTask({ project, session, isOpen }: PlanPartProps) {
  const list = useTasks(project.id);
  if (!isOpen || list === undefined || isEmpty(planIn(list, session.id)))
    return null;
  return (
    <Button
      weight="quiet"
      data-add-task=""
      onClick={({ currentTarget }) =>
        beginNew(project.id, session.id, rootOf(currentTarget))
      }
    >
      <PlusIcon />
      {TASK.add}
    </Button>
  );
}

const isEmpty = ({ tasks, setAside, suggestions }: InPlan): boolean =>
  tasks.length + setAside.length + suggestions.length === 0;

export function TasksPanel({
  project,
  session,
  isOpen,
  isAll = false,
}: {
  project: Project;
  /** Whose plan it is. Undefined for the tasks that are in none. */
  session: Session | undefined;
  isOpen: boolean;
  /** It is one of several, in the list of everything in the project. */
  isAll?: boolean;
}) {
  const list = useTasks(project.id);
  const plan: Plan = session?.id ?? null;
  if (list === undefined) return <p className="tasks-note">{TASK.looking}</p>;
  const here = planIn(list, plan);
  const { tasks, setAside, suggestions } = here;
  const tab = isAll ? undefined : session?.id;
  return (
    <div
      className="tasks-part"
      data-tour-part={isAll ? undefined : "tasks-tab"}
    >
      {!isAll && isEmpty(here) && (
        <p className="tasks-note">{isOpen ? TASK.empty : TASK.emptyClosed}</p>
      )}
      {!isAll && tasks.length + suggestions.length > 1 && tasks.length > 0 && (
        <p className="tasks-note">
          {/* One alone has no order. */}
          {tasks.length > 1 && `${TASK.inOrder} `}
          {suggestions.length > 0 && (
            <button
              type="button"
              className="plan-link"
              onClick={({ currentTarget }) =>
                focusSuggestions(rootOf(currentTarget))
              }
            >
              {SUGGESTION.wait(suggestions.length)}
            </button>
          )}
        </p>
      )}
      {!isAll && <Strays project={project} session={session} />}
      <Ordered
        tasks={tasks}
        all={list.tasks}
        project={project}
        plan={plan}
        tab={tab}
        isOpen={isOpen}
      />
      {!isAll && isOpen && session && (
        <NewForm project={project} session={session} isAlways={isEmpty(here)} />
      )}
      <Waiting
        suggestions={suggestions}
        all={list.tasks}
        project={project}
        tab={tab}
        isOpen={isOpen}
        isAll={isAll}
      />
      {!isAll && isOpen && session && tasks.length > 0 && (
        <Compare session={session} />
      )}
      {setAside.length > 0 && (
        <SetAside
          tasks={setAside}
          project={project}
          tab={tab}
          isOpen={isOpen}
        />
      )}
      {!isAll && (
        <Past project={project} reach={plan} tab={tab} isOpen={isOpen} />
      )}
    </div>
  );
}

/**
 * What the user was writing in a task that isn't in this plan any more. One of
 * no plan is somewhere on the page of all of them, until it is off the list.
 */
export function Strays({
  project,
  session,
}: {
  project: Project;
  session: Session | undefined;
}) {
  const list = useTasks(project.id);
  const written = useDrafts(project.id);
  if (list === undefined) return null;
  const plan: Plan = session?.id ?? null;
  const all = [...list.tasks, ...list.suggestions];
  return [...written].map(([id, draft]) => {
    if (draft.plan !== plan || draft.from === undefined) return null;
    const task = all.find((task) => task.id === id);
    const isThere = task && (plan === null || task.plan_session_id === plan);
    return isThere ? null : (
      <StrayForm
        key={id}
        id={id}
        task={task}
        project={project}
        session={session}
        draft={draft}
      />
    );
  });
}

function Ordered({
  tasks,
  all,
  project,
  plan,
  tab,
  isOpen,
}: {
  tasks: readonly Task[];
  all: readonly Task[];
  project: Project;
  plan: Plan;
  tab: string | undefined;
  isOpen: boolean;
}) {
  const doing = useDoing(project);
  const { held, grip } = useDrag(({ id, to }: Held) => {
    void move({ project: project.id, plan, id }, () => to, doing.run);
  });
  if (tasks.length === 0) return null;
  const others = tasks.filter(({ id }) => id !== held?.id);
  const at = tasks.findIndex(({ id }) => id === held?.id);
  const dropAt = (id: string) => {
    // Where it is already, nothing would happen.
    if (held === undefined || held.to === at) return undefined;
    if (others[held.to]?.id === id) return "before";
    return held.to === others.length && others.at(-1)?.id === id
      ? "after"
      : undefined;
  };
  return (
    <>
      <ol className="tasks">
        {tasks.map((task) => (
          <TaskRow
            key={task.id}
            task={task}
            project={project}
            plan={plan}
            tab={tab}
            shown={tasks}
            all={all}
            isOpen={isOpen}
            grip={grip(task.id)}
            drop={dropAt(task.id)}
            isHeld={held?.id === task.id}
          />
        ))}
      </ol>
      <Trouble of={doing.failed} project={project} session={tab} />
    </>
  );
}

// From a thread that was let go -------------------------------------------------------

function SetAside({
  tasks,
  ...props
}: {
  tasks: readonly Task[];
  project: Project;
  tab: string | undefined;
  isOpen: boolean;
}) {
  const id = useId();
  return (
    <section className="tasks-more" aria-labelledby={id}>
      <h4 id={id}>
        {ASIDE.title} <span className="plan-count">{tasks.length}</span>
      </h4>
      <p className="tasks-note">
        {ASIDE.why(tasks.length)}
        {/* In the plan of a closed session nothing can be done with them. */}
        {props.isOpen && ` ${ASIDE.waits(tasks.length)}`}
      </p>
      <ul className="tasks">
        {tasks.map((task) => (
          <AsideRow key={task.id} task={task} {...props} />
        ))}
      </ul>
    </section>
  );
}

function AsideRow({
  task,
  project,
  tab,
  isOpen,
}: {
  task: Task;
  project: Project;
  tab: string | undefined;
  isOpen: boolean;
}) {
  const { id, number, revision, state } = task;
  const body = useId();
  const row = useRef<HTMLLIElement>(null);
  const doing = useDoing(project);
  const isOpened = useOpened(id);
  const run = async (job: () => Promise<unknown>) => {
    const next = focusNext(rootOf(row.current), id);
    if (await doing.run(job)) next();
  };
  const keep = () =>
    run(async () => {
      await change(project.id, () => call("tasks.restore", { id }));
      announce(ASIDE.isKept(number));
    });
  const takeOff = () =>
    run(async () => {
      await change(project.id, () =>
        call("tasks.drop", { task_id: id, revision }),
      );
      toast({ text: TASK.isDropped(number) });
    });
  return (
    <li ref={row} className="task" data-task={id} data-state={state}>
      <div className="task-line">
        <Head task={task} body={body} isOpened={isOpened} onKeyDown={walk} />
        {isOpen && (
          <div className="task-actions tasks-stay">
            <Button
              weight="quiet"
              busy={doing.busy}
              onClick={() => void keep()}
            >
              {ASIDE.keep}
            </Button>
            <Button
              weight="quiet"
              busy={doing.busy}
              onClick={() => void takeOff()}
            >
              {TASK.drop}
            </Button>
          </div>
        )}
      </div>
      <Trouble of={doing.failed} project={project} session={tab} />
      {isOpened && (
        <div className="task-body" id={body}>
          <Rest of={task} />
          <Source of={task} />
        </div>
      )}
    </li>
  );
}
