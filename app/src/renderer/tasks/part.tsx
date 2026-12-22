// The tasks as a part of the plan. This is all that the page of a plan knows of
// them.

import type { TaskList } from "@goober/protocol";
import {
  NO_SESSION,
  registerPlanPart,
  type Watched,
} from "../workarea/plan/parts.ts";
import { listOf, planIn, plansIn } from "./data/lists.ts";
import { TasksPanel } from "./section.tsx";
import { NOUNS } from "./words.ts";

/** Something that is read from the list, made once for each of its answers. */
function readFrom<T>(project: string, read: (list: TaskList) => T): Watched<T> {
  const { watch, now } = listOf(project);
  let last: { of: TaskList; is: T } | undefined;
  return {
    watch,
    now() {
      const list = now()?.value;
      if (list === undefined) return undefined;
      if (last?.of !== list) last = { of: list, is: read(list) };
      return last.is;
    },
  };
}

registerPlanPart({
  id: "tasks",
  label: "Tasks",
  order: 30,
  nouns: NOUNS,
  covers: (project, session) =>
    readFrom(project, (list) => {
      const here = planIn(list, session).tasks.length;
      const none = planIn(list, null).tasks.length;
      let all = 0;
      for (const { tasks } of plansIn(list).values()) all += tasks.length;
      return { here, none, others: all - here - none };
    }),
  Panel: TasksPanel,
  groups: (project) =>
    readFrom(project, (list) => {
      const counts = new Map<string, number>();
      for (const [plan, { tasks, setAside, suggestions }] of plansIn(list))
        counts.set(
          plan ?? NO_SESSION,
          tasks.length + setAside.length + suggestions.length,
        );
      return counts;
    }),
  Group: ({ project, session, isOpen }) => (
    <TasksPanel project={project} session={session} isOpen={isOpen} />
  ),
});
