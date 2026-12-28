// The open tasks of the plan, one below the other, with every word that a coding
// tool would get of them. None is folded away, and there is no button that takes
// all of them at once without a look: each counts once its last line was in view.

import type { ReviewedTask, Task, TaskReview } from "@goober/protocol";
import { useEffect, useId, useRef } from "react";
import { Button } from "../settings/parts/parts.tsx";
import { Rest, Source, Title, Warnings } from "../tasks/text.tsx";
import { numberOf } from "../tasks/words.ts";
import { type CheckState, hasEarlier, keyOf } from "./data/check.ts";
import { whenSeen } from "./seen.ts";
import { comesAfter, outside, TASKS } from "./words.ts";

interface CheckProps {
  state: CheckState;
  /** All of this one was on the screen. */
  noteSeen: (key: string) => void;
  leaveOut: (task: string, isOut: boolean) => void;
}

export function TaskCheck({ state, noteSeen, leaveOut }: CheckProps) {
  const heading = useId();
  const { review, busy, seen } = state;
  if (review === undefined) return <p className="task-soft">{TASKS.looking}</p>;
  const { tasks, left_out: out } = review;
  const isAgain = hasEarlier(review);
  return (
    <>
      {tasks.length > 0 && (
        <section className="handoff-what" aria-labelledby={heading}>
          <header className="plan-part-head">
            <h3 id={heading}>{TASKS.heading(tasks.length)}</h3>
          </header>
          <p className="handoff-from">{TASKS.inOrder(tasks.length)}</p>
          <ol className="handoff-tasks">
            {tasks.map((each) => (
              <OneTask
                key={each.task.id}
                of={each}
                isAgain={isAgain}
                isUnread={!seen.has(keyOf(each))}
                busy={busy}
                noteSeen={noteSeen}
                leaveOut={() => leaveOut(each.task.id, true)}
              />
            ))}
          </ol>
        </section>
      )}
      {out.length > 0 && (
        <LeftOut
          tasks={out}
          busy={busy}
          putBack={(task) => leaveOut(task, false)}
        />
      )}
      <NotInIt review={review} />
    </>
  );
}

function OneTask({
  of,
  isAgain,
  isUnread,
  busy,
  noteSeen,
  leaveOut,
}: {
  of: ReviewedTask;
  /** There was a check before this one, so it can be new to the user. */
  isAgain: boolean;
  isUnread: boolean;
  busy: boolean;
  noteSeen: (key: string) => void;
  leaveOut: () => void;
}) {
  const { task, since_last: since, seen: isRead, after_not_in_build } = of;
  const end = useRef<HTMLDivElement>(null);
  const key = keyOf(of);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `noteSeen` is new each time.
  useEffect(() => {
    if (end.current) return whenSeen([end.current], () => noteSeen(key));
  }, [key]);
  const isNews = isAgain && since !== "same" && !isRead;
  return (
    <li className="handoff-task">
      <div className="handoff-task-head">
        <h4>
          <span className="task-number">{numberOf(task.number)}</span>{" "}
          <Title of={task.title} />
          {isNews && (
            <span className="handoff-mark">
              {since === "new" ? TASKS.isNew : TASKS.isChanged}
            </span>
          )}
        </h4>
        <Button
          weight="quiet"
          busy={busy}
          aria-label={TASKS.notNowOf(task.number)}
          onClick={leaveOut}
        >
          {TASKS.notNow}
        </Button>
      </div>
      <Rest of={task} />
      <Warnings of={task} />
      <Source of={task} />
      {after_not_in_build.map((each) => (
        <p key={each.task_id} className="task-soft">
          {comesAfter(each)}
        </p>
      ))}
      <div ref={end} data-unread={isUnread || undefined} />
    </li>
  );
}

function LeftOut({
  tasks,
  busy,
  putBack,
}: {
  tasks: readonly Task[];
  busy: boolean;
  putBack: (task: string) => void;
}) {
  const heading = useId();
  return (
    <section className="handoff-what" aria-labelledby={heading}>
      <header className="plan-part-head">
        <h3 id={heading}>{TASKS.leftOut}</h3>
      </header>
      <p className="handoff-from">{TASKS.staysOpen}</p>
      <ul className="handoff-tasks">
        {tasks.map(({ id, number, title }) => (
          <li key={id} className="handoff-task" data-out="">
            <div className="handoff-task-head">
              <h4>
                <span className="task-number">{numberOf(number)}</span>{" "}
                <Title of={title} />
              </h4>
              <Button
                weight="quiet"
                busy={busy}
                aria-label={TASKS.putBackOf(number)}
                onClick={() => putBack(id)}
              >
                {TASKS.putBack}
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** What somebody could think is in it, and isn't. */
function NotInIt({
  review: { set_aside: aside, waiting, outside_scope },
}: {
  review: TaskReview;
}) {
  const words = [
    aside.length > 0 && TASKS.setAside(aside.length),
    waiting > 0 && TASKS.waiting(waiting),
    outside(outside_scope),
  ].filter((it) => it !== false && it !== "");
  if (words.length === 0) return null;
  return <p className="handoff-from">{words.join(" ")}</p>;
}
