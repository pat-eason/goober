// Moving a task in the list. Keys can come faster than answers, so one move
// waits for the one before, and each counts from where the task is by then.

import { Refusal } from "../../nav/data/problems.ts";
import { announce } from "../../settings/parts/messages.ts";
import { call } from "../../shell/engine.ts";
import { TASK } from "../words.ts";
import { change, listOf, type Plan, planIn } from "./lists.ts";
import { placeOfMove, wrongWay } from "./order.ts";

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
