// What waits for a yes in a plan: all suggestions of all messages and of the last
// comparison, below the tasks. They are on no list yet, so they look like
// something to read and not like one more thing to do.

import type { Project, Task } from "@goober/protocol";
import { useId } from "react";
import { toast } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { DownIcon } from "../shell/icons.tsx";
import { isChanged } from "./data/drafts.ts";
import { change } from "./data/lists.ts";
import { setOpened, useOpened } from "./data/opened.ts";
import { drafts } from "./data/writing.ts";
import { focusNextSuggestion, rootOf } from "./focus.ts";
import { walk } from "./row.tsx";
import { SuggestionCard } from "./suggestion.tsx";
import { type Doing, Trouble, useDoing } from "./trouble.tsx";
import { SUGGESTION } from "./words.ts";

export function Waiting({
  suggestions,
  all,
  project,
  tab,
  isOpen,
  isAll,
}: {
  suggestions: readonly Task[];
  /** The tasks to do, in all plans of the project. */
  all: readonly Task[];
  project: Project;
  tab: string | undefined;
  isOpen: boolean;
  /** Among everything in the project it is closed until somebody looks. */
  isAll: boolean;
}) {
  const id = useId();
  const doing = useDoing(project);
  const plan = suggestions[0]?.plan_session_id ?? "none";
  // The name says that it isn't as it is at first.
  const name = `${isAll ? "all/" : ""}suggestions/${plan}`;
  const isOther = useOpened(name);
  const isOpened = isOther === isAll;
  if (suggestions.length === 0) return null;
  return (
    <section className="tasks-more" data-waiting aria-labelledby={id}>
      <div className="task-line">
        <h4 id={id}>
          <button
            type="button"
            className="task-open tasks-fold"
            data-suggestions=""
            aria-expanded={isOpened}
            onClick={() => setOpened(name, !isOther)}
            onKeyDown={walk}
          >
            <DownIcon />
            {SUGGESTION.title}{" "}
            <span className="plan-count">
              {suggestions.length.toLocaleString("en")}
            </span>
          </button>
        </h4>
        {isOpen && isOpened && suggestions.length > 1 && (
          <SkipAll suggestions={suggestions} project={project} doing={doing} />
        )}
      </div>
      <Trouble of={doing.failed} project={project} session={tab} />
      {isOpened && (
        <>
          <p className="tasks-note">{SUGGESTION.why}</p>
          <ul className="suggestions">
            {suggestions.map((task) => (
              <SuggestionCard
                key={task.id}
                task={task}
                all={all}
                project={project}
                tab={tab}
                isOpen={isOpen}
              />
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

/** All of them in one click. There is nothing like it for a yes. */
export function SkipAll({
  suggestions,
  project,
  doing,
}: {
  suggestions: readonly Task[];
  project: Project;
  doing: Doing;
}) {
  const skip = async (root: Element | null) => {
    const next = focusNextSuggestion(root, "");
    let skipped = 0;
    await doing.run(() =>
      change(project.id, async () => {
        let last: { seq: number; value: Task } | undefined;
        for (const { id, revision } of suggestions) {
          last = await call("tasks.drop", { task_id: id, revision });
          skipped += 1;
          const draft = drafts.of(project.id).get(id);
          if (draft && !isChanged(draft)) drafts.forget(project.id, id);
        }
        return last ?? { seq: 0, value: undefined };
      }),
    );
    if (skipped > 0) toast({ text: SUGGESTION.areSkipped(skipped) });
    next();
  };
  return (
    <Button
      weight="quiet"
      busy={doing.busy}
      onClick={({ currentTarget }) => void skip(rootOf(currentTarget))}
    >
      {suggestions.length === 1 ? SUGGESTION.skip : SUGGESTION.skipAll}
    </Button>
  );
}
