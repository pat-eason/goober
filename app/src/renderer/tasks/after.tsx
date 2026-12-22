// What a task comes after. The engine keeps the whole list of it, so what this
// page can't show, such as a task that is marked as done, stays in it.

import type { Project, Task } from "@goober/protocol";
import { useState } from "react";
import { Button } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { change } from "./data/lists.ts";
import { above } from "./data/order.ts";
import { setOpened, useOpened } from "./data/writing.ts";
import { Title } from "./text.tsx";
import { Trouble, useDoing } from "./trouble.tsx";
import { numberOf, TASK } from "./words.ts";

/**
 * The tasks that it waits for, by what people call them. What is marked as done
 * is nothing to wait for any more.
 */
export function waitsFor(
  { after, after_elsewhere }: Task,
  all: readonly Task[],
): string[] {
  const elsewhere = new Map(after_elsewhere.map((it) => [it.task_id, it]));
  return after.flatMap((id) => {
    const other = elsewhere.get(id);
    if (other)
      return other.state === "done" ? [] : [TASK.elsewhere(other.number)];
    const here = all.find((task) => task.id === id);
    return here ? [numberOf(here.number)] : [];
  });
}

/** Under this name it is opened, from the menu of the task too. */
export const chooserOf = (id: string): string => `after/${id}`;

export function ComesAfter({
  task,
  shown,
  all,
  project,
  isOpen,
}: {
  task: Task;
  /** Those of the same plan, in their order. */
  shown: readonly Task[];
  all: readonly Task[];
  project: Project;
  isOpen: boolean;
}) {
  const { id, number, after, after_elsewhere } = task;
  const isChoosing = useOpened(chooserOf(id));
  const doing = useDoing(project);
  // What was clicked, until the list says it too.
  const [wanted, setWanted] = useState<readonly string[]>();
  const now = wanted ?? after;
  const waits = waitsFor(task, all);
  const choices = above(shown, id);
  const elsewhere = after_elsewhere.filter(({ state }) => state !== "done");
  const canChoose = isOpen && choices.length + elsewhere.length > 0;
  const set = async (other: string, isAfter: boolean) => {
    const next = isAfter
      ? [...now, other]
      : now.filter((each) => each !== other);
    setWanted(next);
    await doing.run(
      () =>
        change(project.id, () =>
          call("tasks.set_deps", { task_id: id, after: next }),
        ),
      "",
    );
    setWanted(undefined);
  };
  const box = (other: { id: string; number: number }, title?: Task) => (
    <label key={other.id} className="task-choice">
      <input
        type="checkbox"
        checked={now.includes(other.id)}
        aria-disabled={doing.busy || undefined}
        onChange={({ target }) => {
          if (!doing.busy) void set(other.id, target.checked);
        }}
      />
      <span className="task-number">{numberOf(other.number)}</span>
      {title ? (
        <Title of={title.title} />
      ) : (
        <span className="task-soft">{TASK.isElsewhere}</span>
      )}
    </label>
  );
  return (
    <>
      {(waits.length > 0 || canChoose) && (
        <p className="task-soft">
          {waits.length > 0 && `${TASK.after(waits)}. `}
          {canChoose && (
            <button
              type="button"
              className="plan-link"
              aria-expanded={isChoosing}
              onClick={() => setOpened(chooserOf(id), !isChoosing)}
            >
              {waits.length > 0 ? TASK.changeAfter : TASK.setAfter}
            </button>
          )}
        </p>
      )}
      {isChoosing && canChoose && (
        <fieldset className="plain task-after">
          <legend className="label">{TASK.whatAfter(number)}</legend>
          <div className="task-choices">
            {choices.map((other) => box(other, other))}
            {elsewhere.map((it) => box({ id: it.task_id, number: it.number }))}
          </div>
          <p className="task-soft">{TASK.onlyAbove}</p>
          <Trouble of={doing.failed} project={project} session={undefined} />
          <Button onClick={() => setOpened(chooserOf(id), false)}>
            {TASK.close}
          </Button>
        </fieldset>
      )}
    </>
  );
}
