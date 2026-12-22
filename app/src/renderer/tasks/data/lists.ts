// The tasks of a project, as the engine has them. One answer has those of every
// plan, so the page of a session, its header and the list of everything in the
// project can never say different things about one task.
//
// Nothing is shown before the engine has done it. It is on this Mac and answers
// at once, and what it refuses would have to be taken back.

import type {
  PastState,
  PlanScope,
  Task,
  TaskList,
  Versioned,
} from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { placesSettled } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";

/** Many events come with one deletion or one check. */
const TOGETHER_MS = 30;
/** A command was done, but the list doesn't come. The connection may be lost. */
const LONGEST_WAIT_MS = 2_000;

/**
 * Whether it can change what a list says: the tasks themselves, and the threads
 * and messages that they came from.
 */
const changesTasks =
  (project: string) =>
  (message: Delivery): boolean => {
    if (message.push !== "event") return false;
    const { kind, data } = message;
    if (kind.startsWith("task.")) return data.project_id === project;
    return (
      kind.startsWith("thread.") ||
      kind === "message.purged" ||
      kind === "session.purged"
    );
  };

type Known = Versioned<TaskList>;
const lists = new Map<string, Asked<Known>>();

/** There is one for each project, for as long as the window is there. */
export function listOf(project: string): Asked<Known> {
  let list = lists.get(project);
  if (list === undefined) {
    list = new Asked(
      () => call("tasks.list", { project_id: project, scope: "all" }),
      changesTasks(project),
      TOGETHER_MS,
    );
    lists.set(project, list);
  }
  return list;
}

/** Undefined until it is known. */
export function useTasks(project: string): TaskList | undefined {
  const { watch, now } = listOf(project);
  return useSyncExternalStore(watch, now)?.value;
}

/** One of them, also when it is over. Undefined until it is known. */
export function useTask(id: string): Task | undefined {
  const { watch, now } = useMemo(
    () =>
      new Asked(
        async () => (await call("tasks.get", { id })).value,
        (message) =>
          message.push === "event" &&
          message.kind.startsWith("task.") &&
          message.entity_id === id,
        TOGETHER_MS,
      ),
    [id],
  );
  return useSyncExternalStore(watch, now);
}

/**
 * Carry out a command and wait until the list says the same. So what is drawn
 * after it has what came of it, and the keyboard can go there. It comes after what
 * the page shows of the session already, such as that it is open again.
 */
export async function change<T>(
  project: string,
  command: () => Promise<Versioned<T>>,
): Promise<T> {
  await placesSettled(project);
  const { seq, value } = await command();
  const list = listOf(project);
  await new Promise<void>((done) => {
    const look = () => {
      if ((list.now()?.seq ?? -1) >= seq) finish();
    };
    const stop = list.watch(look);
    const finish = () => {
      clearTimeout(timer);
      stop();
      done();
    };
    const timer = setTimeout(finish, LONGEST_WAIT_MS);
    list.soon();
  });
  return value;
}

// By whose plan it is in -------------------------------------------------------

/** The plan of a session, or null for the tasks that are in none. */
export type Plan = string | null;

export interface InPlan {
  /** To do, in their order. */
  tasks: readonly Task[];
  /** From a thread that was let go. The user says what becomes of them. */
  setAside: readonly Task[];
  /** They wait for a yes, the oldest first. */
  suggestions: readonly Task[];
}

const inPlan = new WeakMap<TaskList, ReadonlyMap<Plan, InPlan>>();
const EMPTY: InPlan = { tasks: [], setAside: [], suggestions: [] };

/** What is in each plan of the project that has something in it. */
export function plansIn(list: TaskList): ReadonlyMap<Plan, InPlan> {
  const known = inPlan.get(list);
  if (known !== undefined) return known;
  const { tasks, suggestions } = list;
  const all = [...tasks, ...suggestions];
  const plans = new Map<Plan, InPlan>();
  for (const plan of new Set(all.map((task) => task.plan_session_id))) {
    const isHere = (task: Task) => task.plan_session_id === plan;
    const here = tasks.filter(isHere);
    plans.set(plan, {
      tasks: here.filter(({ set_aside }) => !set_aside),
      setAside: here.filter(({ set_aside }) => set_aside),
      suggestions: suggestions.filter(isHere),
    });
  }
  inPlan.set(list, plans);
  return plans;
}

export const planIn = (list: TaskList, plan: Plan): InPlan =>
  plansIn(list).get(plan) ?? EMPTY;

// What is over -----------------------------------------------------------------

/** The plans that are asked about: one of them, or everything in the project. */
export type Reach = Plan | "all";

const scopeOf = (reach: Reach): PlanScope => {
  if (reach === null) return "none";
  return reach === "all" ? "all" : { session: reach };
};

/** How many there are, also of those that nobody has opened. */
export type Over = Pick<TaskList, "done" | "dropped">;

export function useOver(project: string, reach: Reach): Over | undefined {
  const asked = useMemo(
    () =>
      new Asked<Over>(
        async () => {
          const scope = scopeOf(reach);
          const list = await call("tasks.list", { project_id: project, scope });
          const { done, dropped } = list.value;
          return { done, dropped };
        },
        changesTasks(project),
        TOGETHER_MS,
      ),
    [project, reach],
  );
  return useSyncExternalStore(asked.watch, asked.now);
}

export interface Past {
  /** The latest first. */
  tasks: readonly Task[];
  hasMore: boolean;
}

const PAGE = 30;

/** Those that are done or dropped, and more of them when asked for. */
function pastOf(project: string, reach: Reach, state: PastState) {
  let wanted = 1;
  const asked = new Asked<Past>(
    async () => {
      const tasks: Task[] = [];
      let after: number | null = null;
      let page = 0;
      do {
        const found: { items: Task[]; next: number | null } = await call(
          "tasks.past",
          {
            project_id: project,
            scope: scopeOf(reach),
            state,
            limit: PAGE,
            ...(after === null ? {} : { after }),
          },
        );
        tasks.push(...found.items);
        after = found.next;
        page += 1;
      } while (after !== null && page < wanted);
      return { tasks, hasMore: after !== null };
    },
    changesTasks(project),
    TOGETHER_MS,
  );
  const more = () => {
    wanted += 1;
    asked.soon();
  };
  return { asked, more };
}

export function usePast(
  project: string,
  reach: Reach,
  state: PastState,
): { past: Past | undefined; more: () => void } {
  const { asked, more } = useMemo(
    () => pastOf(project, reach, state),
    [project, reach, state],
  );
  return { past: useSyncExternalStore(asked.watch, asked.now), more };
}
