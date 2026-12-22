// The tasks of one plan, in their order.

import type { Project, Session, Task } from "@goober/protocol";
import { written } from "../identifiers/names.tsx";
import { useThreads } from "../threads/data/threads.ts";
import { ThreadName } from "../threads/names.tsx";
import { planIn, useTasks } from "./data/lists.ts";
import { ASKED, EMPTY, IN_ORDER, LOOKING } from "./words.ts";
import "./tasks.css";

export function TasksPanel({
  project,
  session,
}: {
  project: Project;
  /** Whose plan it is. Undefined for the tasks that are in none. */
  session: Session | undefined;
  isOpen: boolean;
}) {
  const list = useTasks(project.id);
  if (list === undefined) return <p className="tasks-note">{LOOKING}</p>;
  const { tasks } = planIn(list, session?.id ?? null);
  if (tasks.length === 0) return <p className="tasks-note">{EMPTY}</p>;
  return (
    <>
      <p className="tasks-note">{IN_ORDER}</p>
      <ol className="tasks">
        {tasks.map((task) => (
          <TaskRow key={task.id} task={task} />
        ))}
      </ol>
    </>
  );
}

function TaskRow({ task }: { task: Task }) {
  const { number, title, state } = task;
  return (
    <li className="task" data-task={task.id} data-state={state}>
      <div className="task-line">
        <span className="task-number">#{number}</span>
        <bdi className="task-title">{written(title)}</bdi>
        {state === "asked" && <span className="task-state">{ASKED}</span>}
      </div>
      {task.thread_id !== null && task.session_id !== null && (
        <p className="task-notes">
          <FromThread session={task.session_id} thread={task.thread_id} />
        </p>
      )}
    </li>
  );
}

/** The thread that it came up in, which has no plan of its own. */
function FromThread({ session, thread }: { session: string; thread: string }) {
  const threads = useThreads(session)?.threads;
  const it = threads?.get(thread);
  return it && threads && <ThreadName threads={threads} thread={it} />;
}
