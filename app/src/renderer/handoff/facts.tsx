// What starts, beside the text: the tool, and the folder and branch that it works
// on. Before the engine has answered, these say what the app knows already. What
// only the engine knows is left out, with room for it while an answer is on its
// way, so that nothing moves when it comes.

import type { HandoffPreview, Project } from "@goober/protocol";
import { type ReactNode, useId } from "react";
import { FolderPath, marked, written } from "../identifiers/names.tsx";
import { here, placeOf } from "../nav/places.ts";
import { WHY_THAT_MATTERS } from "../reading/words.ts";
import { useTasks } from "../tasks/data/lists.ts";
import { nameOf, type Runnable } from "../tools/names.ts";
import { OwnSettings } from "../tools/project.tsx";
import type { Fact } from "./changes.ts";
import type { ToolChoice } from "./tools.ts";
import {
  afterReading,
  FACTS,
  NOTES,
  sizeOf,
  writtenOutWords,
} from "./words.ts";

/** One of two, when both are here. It is as high with one of them as with both. */
export function ToolPicker({
  choice: { tool, offered, isNone },
  choose,
}: {
  choice: ToolChoice;
  /** Undefined when there is nothing to choose any more. */
  choose: ((tool: Runnable) => void) | undefined;
}) {
  const name = useId();
  return (
    <fieldset className="plain handoff-tool">
      <legend className="unseen">{FACTS.tool}</legend>
      {/* A legend has a place of its own, and this one is beside the choice. */}
      <span className="label" aria-hidden="true">
        {FACTS.tool}
      </span>
      {choose !== undefined && offered.length > 1 ? (
        <div className="modes">
          {offered.map((each) => (
            <label key={each}>
              <input
                type="radio"
                name={name}
                checked={each === tool}
                onChange={() => choose(each)}
              />
              {nameOf(each)}
            </label>
          ))}
        </div>
      ) : (
        <p className="handoff-only-tool">
          {isNone ? FACTS.noTool : nameOf(tool)}
        </p>
      )}
    </fieldset>
  );
}

const NOTHING: ReadonlySet<Fact> = new Set();

export function Facts({
  preview,
  isComing,
  changed = NOTHING,
  project,
  tool,
  tasks,
}: {
  /** Undefined before the first one. */
  preview: HandoffPreview | undefined;
  /** The engine is asked for it. */
  isComing: boolean;
  /** What says something else than when the user looked. */
  changed?: ReadonlySet<Fact> | undefined;
  project: Project;
  /** Undefined when there is none that could start. */
  tool: Runnable | undefined;
  /** What was said about the open tasks. Undefined when there are none. */
  tasks: ReactNode;
}) {
  const { path, branch: known } = project.workspace;
  const branch = preview === undefined ? written(known) : preview.folder.branch;
  const mark = (fact: Fact) =>
    changed.has(fact) && (
      <span className="handoff-mark">{FACTS.isChanged}</span>
    );
  return (
    <section
      className="handoff-facts"
      aria-label={FACTS.title}
      data-known={preview !== undefined || undefined}
    >
      <dl>
        <Line
          name={FACTS.folder}
          says={
            <FolderPath of={preview ? { text: preview.folder.path } : path} />
          }
          mark={mark("folder")}
        />
        <Line
          name={FACTS.branch}
          says={
            branch ? (
              <bdi className="code">{marked(branch)}</bdi>
            ) : (
              preview && FACTS.noBranch
            )
          }
          mark={mark("branch")}
          isComing={isComing}
        />
        <Line
          name={FACTS.version}
          says={preview && marked(preview.tool.version)}
          mark={mark("version")}
          isComing={isComing}
        />
        <Line
          name={FACTS.size}
          says={preview && sizeOf(preview)}
          isComing={isComing}
        />
        <Line name={FACTS.tasks} says={tasks} mark={mark("tasks")} />
      </dl>
      {preview && <AfterReading of={preview} />}
      {preview &&
        writtenOutWords(preview.tool.id, preview.written_out).map((words) => (
          <p key={words} className="note">
            {words}
          </p>
        ))}
      {preview?.notes.map(({ code, message }) => (
        <p key={code} className="note">
          {NOTES[code]?.(preview.tool.id) ?? message}{" "}
          {code === "hooks_not_trusted" && (
            <a href={placeOf.toolReports(here())}>{FACTS.reports}</a>
          )}
        </p>
      ))}
      {tool !== undefined && <OwnSettings tool={tool} project={project.id} />}
    </section>
  );
}

/**
 * The tasks and decisions in the text that carry the mark. The text itself is what
 * the tool gets, to the letter, so it has no place for one.
 */
function AfterReading({
  of: { project_id, tasks, decisions },
}: {
  of: HandoffPreview;
}) {
  const known = useTasks(project_id)?.tasks ?? [];
  const isMarked = new Set(
    known.filter(({ after_reading }) => after_reading).map(({ id }) => id),
  );
  const numbers = tasks
    .filter(({ task_id }) => isMarked.has(task_id))
    .map(({ number }) => number);
  const questions = [...decisions.decided, ...decisions.open]
    .filter(({ after_reading }) => after_reading)
    .map(({ question }) => marked(question));
  if (numbers.length + questions.length === 0) return null;
  return (
    <p className="note" title={WHY_THAT_MATTERS}>
      {afterReading(numbers, questions)}
    </p>
  );
}

/** Not there without anything to say, and an empty place while that is coming. */
function Line({
  name,
  says,
  mark,
  isComing = false,
}: {
  name: string;
  says: ReactNode;
  mark?: ReactNode;
  isComing?: boolean;
}) {
  if (says)
    return (
      <>
        <dt>{name}</dt>
        <dd>
          {says}
          {mark}
        </dd>
      </>
    );
  if (!isComing) return null;
  return (
    <>
      <dt className="handoff-place" aria-hidden="true">
        {name}
      </dt>
      <dd className="handoff-place" aria-hidden="true" />
    </>
  );
}
