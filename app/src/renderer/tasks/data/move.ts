// Moving a task in the list, and from one plan to another.

import type { Task } from "@goober/protocol";
import { plainSession } from "../../identifiers/names.tsx";
import { hasCode, Refusal } from "../../nav/data/problems.ts";
import { readAll } from "../../nav/data/workspace.ts";
import { announce } from "../../settings/parts/messages.ts";
import { call } from "../../shell/engine.ts";
import { MOVE, TASK } from "../words.ts";
import { change, listOf, type Plan, planIn } from "./lists.ts";
import { setOpened } from "./opened.ts";
import { placeOfMove, wrongWay } from "./order.ts";
import { drafts } from "./writing.ts";

// In its list. Keys can come faster than answers, so one move waits for the one
// before, and each counts from where the task is by then.

/** From its place now, counted from 0, to the one that it is to have. */
export type To = (at: number) => number;

export const UP: To = (at) => at - 1;
export const DOWN: To = (at) => at + 1;
export const TOP: To = () => 0;
export const END: To = () => Number.MAX_SAFE_INTEGER;

let last: Promise<unknown> = Promise.resolve();

/** `run` is how the row carries something out: see trouble.tsx. */
export function move(
  { project, plan, id }: { project: string; plan: Plan; id: string },
  to: To,
  run: (job: () => Promise<unknown>, undone: string) => Promise<boolean>,
): Promise<boolean> {
  const job = async () => {
    const list = listOf(project).now()?.value;
    if (list === undefined) return;
    const shown = planIn(list, plan).tasks;
    const at = shown.findIndex((task) => task.id === id);
    const before = placeOfMove(list.tasks, shown, id, to(at));
    if (before === undefined) return;
    const wrong = wrongWay(list.tasks, id, before);
    if (wrong) throw new Refusal(TASK.wrongSide(wrong.later, wrong.earlier));
    await change(project, () =>
      call("tasks.reorder", { task_id: id, before_task_id: before }),
    );
    const now = planIn(listOf(project).now()?.value ?? list, plan).tasks;
    const place = now.findIndex((task) => task.id === id);
    const number = now[place]?.number;
    if (number !== undefined)
      announce(TASK.isIn(number, place + 1, now.length));
  };
  const next = last.then(() => run(job, TASK.notMoved));
  last = next;
  return next;
}

// To another plan. The engine is told where the user sees it, and does nothing
// when it isn't there any more, or says something else.

/** In whose plan it is, as part of a sentence. Undefined for none. */
export const planName = (plan: Plan): string | undefined =>
  plan === null
    ? undefined
    : plainSession(readAll("sessions").get(plan), MOVE.unknown);

export async function moveTo(task: Task, from: Plan, to: Plan): Promise<void> {
  const { id, project_id: project, revision } = task;
  try {
    await change(project, async () => {
      const moved = await call("tasks.move", {
        task_id: id,
        revision,
        from_session: from,
        to_session: to,
      });
      drafts.follow(project, id, to);
      return moved;
    });
  } catch (error) {
    throw await reasonOf(error, task, to);
  }
}

/** What is true of it by now is on the page before anything is said about it. */
async function reasonOf(
  error: unknown,
  { id, number, project_id: project }: Task,
  to: Plan,
): Promise<unknown> {
  if (hasCode(error, "session_not_open"))
    return new Refusal(MOVE.isClosed(planName(to) ?? MOVE.unknown));
  const isMoved = hasCode(error, "task_moved");
  if (!isMoved && !hasCode(error, "task_changed")) return error;
  try {
    const now = await change(project, () => call("tasks.get", { id }));
    if (!isMoved) setOpened(id, true);
    // Once that is drawn it is clear whether its row is still there.
    await new Promise((done) => setTimeout(done));
    return new Refusal(
      isMoved
        ? MOVE.wasMoved(number, planName(now.plan_session_id))
        : MOVE.wasChanged(number),
    );
  } catch {
    return error;
  }
}
