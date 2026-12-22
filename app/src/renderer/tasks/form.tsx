// The fields in which a task is written: a new one, or other words for one that
// is there. What is in them is kept in data/writing.ts with every letter, so a
// form can go off the page at any time and nothing is lost.

import type { Project, Session, Task } from "@goober/protocol";
import { type ReactNode, useId, useRef, useState } from "react";
import { plainSession } from "../identifiers/names.tsx";
import { explain, fieldOf } from "../nav/data/problems.ts";
import { useAll } from "../nav/data/workspace.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button, TextField } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import {
  BLANK,
  type Draft,
  isChanged,
  isSame,
  newIn,
  type Words,
} from "./data/drafts.ts";
import { change } from "./data/lists.ts";
import { drafts, useDrafts, wordsOf } from "./data/writing.ts";
import { focusAdd, focusForm, focusTask, rootOf } from "./focus.ts";
import { Rest, Title } from "./text.tsx";
import { type Doing, Trouble, useDoing } from "./trouble.tsx";
import { FORM, MOST } from "./words.ts";

type Field = keyof Words;
/** By the names that the engine has for them. */
const FIELDS: Readonly<Record<string, Field>> = {
  title: "title",
  details: "details",
  done_when: "doneWhen",
};

/** What is wrong with it before anybody is asked. */
function problemOf(field: Field, text: string): string | undefined {
  const length = [...text].length;
  return length > MOST[field] ? FORM.tooLong(MOST[field], length) : undefined;
}

const canSave = (words: Words): boolean =>
  words.title.trim() !== "" &&
  (Object.keys(words) as Field[]).every(
    (field) => problemOf(field, words[field]) === undefined,
  );

function WordsForm({
  id,
  name,
  label = FORM.title,
  isLong = true,
  words,
  write,
  doing,
  project,
  session,
  action,
  isOff = false,
  save,
  leave,
  leaveWord = FORM.cancel,
  more,
  children,
}: {
  /** Of the task, or that of the new one in this plan. */
  id: string;
  /** For a screen reader: what is changed here. */
  name?: string;
  /** Above the first field. */
  label?: string;
  isLong?: boolean | undefined;
  words: Words;
  write: (words: Words) => void;
  doing: Doing;
  project: Project;
  session: string | undefined;
  action: string;
  /** Something has to be chosen first, which is in `children`. */
  isOff?: boolean;
  save: () => void;
  /** Undefined when the form is always there. */
  leave: (() => void) | undefined;
  leaveWord?: string;
  /** Beside the buttons. */
  more?: ReactNode;
  /** Between the fields and the buttons. */
  children?: ReactNode;
}) {
  const form = useRef<HTMLFormElement>(null);
  const [isTried, setIsTried] = useState(false);
  const { failed, busy } = doing;
  const wrong = failed && FIELDS[fieldOf(failed.error) ?? ""];
  const problemAt = (field: Field) => {
    const own = problemOf(field, words[field]);
    if (own !== undefined) return own;
    if (field === "title" && isTried && words.title.trim() === "")
      return FORM.empty;
    return failed && wrong === field ? explain(failed.error) : undefined;
  };
  const submit = () => {
    if (busy || isOff) return;
    setIsTried(!canSave(words));
    if (canSave(words)) save();
    else if (words.title.trim() === "")
      form.current?.querySelector("input")?.focus();
  };
  const field = (field: Field) => ({
    value: words[field],
    onText: (text: string) => write({ ...words, [field]: text }),
    problem: problemAt(field),
  });
  return (
    <form
      ref={form}
      className="task-form"
      data-form={id}
      aria-label={name}
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Enter" && event.metaKey) submit();
        else if (event.key === "Escape" && leave) leave();
        else return;
        event.preventDefault();
        event.stopPropagation();
      }}
    >
      <TextField label={label} {...field("title")} />
      {isLong && (
        <>
          <TextField label={FORM.details} lines={3} {...field("details")} />
          <TextField
            label={FORM.doneWhen}
            placeholder={FORM.doneWhenNote}
            lines={2}
            {...field("doneWhen")}
          />
        </>
      )}
      {children}
      {wrong === undefined && (
        <Trouble of={failed} project={project} session={session} />
      )}
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy} disabled={isOff}>
          {action}
        </Button>
        {more}
        {leave && (
          <Button weight="quiet" onClick={leave}>
            {leaveWord}
          </Button>
        )}
      </div>
    </form>
  );
}

/** Give up what was written, with a way back. */
function giveUp(project: string, id: string, draft: Draft): void {
  drafts.forget(project, id);
  if (!isChanged(draft)) return;
  toast({
    text: FORM.isGone,
    undo: async () => drafts.write(project, id, draft),
  });
}

/**
 * After something was saved. Whoever went on typing in the meantime goes on, and
 * what they have now is a change of what was saved.
 */
function settle(project: string, saved: Words, task: Task): boolean {
  const now = drafts.of(project).get(task.id);
  if (now === undefined || isSame(now.words, saved)) {
    drafts.forget(project, task.id);
    return true;
  }
  const { number, revision } = task;
  drafts.write(project, task.id, {
    ...now,
    from: { number, revision, words: saved },
  });
  return false;
}

// A task that is there ---------------------------------------------------------------

export function EditForm({
  task,
  project,
  session,
  draft,
  adds,
}: {
  task: Task;
  project: Project;
  session: string | undefined;
  draft: Draft;
  /** Of a suggestion: saving it says yes to it as well. */
  adds?: {
    label: string;
    /** With the words that were just written. */
    job: (saved: Task) => Promise<unknown>;
    /** Where the keyboard goes on. */
    next: () => void;
  };
}) {
  const box = useRef<HTMLDivElement>(null);
  const doing = useDoing(project);
  const { id, number, revision, state } = task;
  const { words, from } = draft;
  const now = wordsOf(task);
  // Something that says the same as before, or what is in the fields, is no
  // surprise to anybody.
  const isOther =
    from !== undefined &&
    from.revision !== revision &&
    !isSame(now, from.words) &&
    !isSame(now, words);
  const isChoice = isOther && !doing.busy;
  const leave = () => {
    const root = rootOf(box.current);
    giveUp(project.id, id, draft);
    focusTask(root, id);
  };
  const save = async () => {
    const root = rootOf(box.current);
    const isOver = state === "asked" || state === "done";
    const isAsBefore = !isOver && isSame(words, now);
    if (isAsBefore && adds === undefined) return leave();
    let saved = task;
    const isDone = await doing.run(
      async () => {
        if (!isAsBefore)
          saved = await change(project.id, () =>
            call("tasks.edit", {
              task_id: id,
              revision,
              title: words.title,
              details: words.details,
              done_when: words.doneWhen,
            }),
          );
        await adds?.job(saved);
      },
      adds ? FORM.notAdded : FORM.notSaved,
    );
    if (!isDone) return;
    if (!adds) announce(FORM.isSaved(number));
    if (!settle(project.id, words, saved)) return;
    if (adds) adds.next();
    else focusTask(root, id);
  };
  return (
    <div ref={box}>
      <WordsForm
        id={id}
        name={FORM.change(number)}
        words={words}
        write={(words) => drafts.write(project.id, id, { ...draft, words })}
        doing={doing}
        project={project}
        session={session}
        action={
          adds?.label ?? (state === "asked" ? FORM.saveAndOpen : FORM.save)
        }
        isOff={isChoice}
        save={() => void save()}
        leave={leave}
      >
        {state === "asked" && <p className="task-soft">{FORM.wasAsked}</p>}
        {isChoice && (
          <Changed
            task={task}
            keep={() => {
              drafts.write(project.id, id, {
                ...draft,
                from: { number, revision, words: now },
              });
              focusForm(rootOf(box.current), id);
            }}
            take={leave}
          />
        )}
      </WordsForm>
    </div>
  );
}

/** Somebody has changed it since. Both are on the page, and the user says which. */
function Changed({
  task,
  keep,
  take,
}: {
  task: Task;
  keep: () => void;
  take: () => void;
}) {
  const id = useId();
  return (
    <section className="task-changed" aria-labelledby={id}>
      <p id={id} role="alert">
        {FORM.changed(task.number)}
      </p>
      <blockquote>
        <Title of={task.title} />
        <Rest of={task} />
      </blockquote>
      <p className="task-soft">{FORM.chooseFirst}</p>
      <div className="buttons">
        <Button onClick={keep}>{FORM.keepMine}</Button>
        <Button onClick={take}>{FORM.takeTheirs}</Button>
      </div>
    </section>
  );
}

// A new one ---------------------------------------------------------------------------

const toAdd = (project: Project, session: string | null, words: Words) => ({
  project_id: project.id,
  ...(session === null ? {} : { session_id: session }),
  title: words.title,
  details: words.details,
  done_when: words.doneWhen,
});

/** Open the form for a new one in this plan. The user has asked for it. */
export function beginNew(
  project: string,
  session: string,
  root: Element | null,
): void {
  const id = newIn(session);
  if (!drafts.of(project).has(id))
    drafts.write(project, id, { words: BLANK, plan: session });
  focusForm(root, id);
}

/**
 * At the end of the list, where the new one comes to stand. It stays there for
 * the next one until the user closes it, and in an empty plan it is always there.
 */
export function NewForm({
  project,
  session,
  isAlways,
}: {
  project: Project;
  session: Session;
  isAlways: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const doing = useDoing(project);
  const id = newIn(session.id);
  const known = useDrafts(project.id).get(id);
  if (known === undefined && !isAlways) return null;
  const draft: Draft = known ?? { words: BLANK, plan: session.id };
  const { words, isLong = false } = draft;
  const write = (words: Words) =>
    drafts.write(project.id, id, { ...draft, words });
  const save = async () => {
    const root = rootOf(box.current);
    let made: Task | undefined;
    const isDone = await doing.run(async () => {
      made = await change(project.id, () =>
        call("tasks.add", toAdd(project, session.id, words)),
      );
    }, FORM.notAdded);
    if (!isDone || made === undefined) return;
    announce(FORM.isAdded(made.number));
    const now = drafts.of(project.id).get(id);
    if (now === undefined || isSame(now.words, words))
      drafts.write(project.id, id, { ...draft, words: BLANK });
    focusForm(root, id);
  };
  return (
    <div ref={box} className="task-new">
      <WordsForm
        id={id}
        label={FORM.fresh}
        isLong={isLong}
        words={words}
        write={write}
        doing={doing}
        project={project}
        session={session.id}
        action={FORM.add}
        save={() => void save()}
        leave={
          isAlways
            ? undefined
            : () => {
                const root = rootOf(box.current);
                giveUp(project.id, id, draft);
                focusAdd(root);
              }
        }
        more={
          !isLong && (
            <Button
              weight="quiet"
              onClick={() => {
                drafts.write(project.id, id, { ...draft, isLong: true });
                requestAnimationFrame(() =>
                  box.current?.querySelector("textarea")?.focus(),
                );
              }}
            >
              {FORM.withMore}
            </Button>
          )
        }
      />
    </div>
  );
}

// One that has gone while the user wrote -------------------------------------------------

/** It is in another plan by now, or off the list. What was written is still here. */
export function StrayForm({
  id,
  task,
  project,
  session,
  draft,
}: {
  id: string;
  /** Undefined when it is off the list. */
  task: Task | undefined;
  project: Project;
  /** In whose plan it was. */
  session: Session | undefined;
  draft: Draft;
}) {
  const doing = useDoing(project);
  const plan = useAll("sessions").get(task?.plan_session_id ?? "");
  const number = draft.from?.number ?? 0;
  const { words } = draft;
  const save = async () => {
    let isDone: boolean;
    if (task === undefined)
      isDone = await doing.run(
        () =>
          change(project.id, () =>
            call("tasks.add", toAdd(project, session?.id ?? null, words)),
          ),
        FORM.notAdded,
      );
    else
      isDone = await doing.run(
        () =>
          change(project.id, () =>
            call("tasks.edit", {
              task_id: id,
              revision: task.revision,
              title: words.title,
              details: words.details,
              done_when: words.doneWhen,
            }),
          ),
        FORM.notSaved,
      );
    if (isDone) drafts.forget(project.id, id);
  };
  const isOther =
    task !== undefined &&
    draft.from !== undefined &&
    task.revision !== draft.from.revision;
  let what = FORM.leftTheList(number);
  if (task !== undefined)
    what =
      task.plan_session_id === null
        ? FORM.movedOut(number)
        : FORM.movedTo(number, plainSession(plan));
  return (
    <section className="task-stray" aria-label={what}>
      <p role="alert">{what}</p>
      <WordsForm
        id={id}
        words={words}
        write={(words) => drafts.write(project.id, id, { ...draft, words })}
        doing={doing}
        project={project}
        session={session?.id}
        action={task === undefined ? FORM.addAsNew : FORM.save}
        isOff={isOther}
        save={() => void save()}
        leave={() => giveUp(project.id, id, draft)}
        leaveWord={FORM.discard}
      >
        {isOther && (
          <Changed
            task={task}
            keep={() =>
              drafts.write(project.id, id, {
                ...draft,
                from: {
                  number,
                  revision: task.revision,
                  words: wordsOf(task),
                },
              })
            }
            take={() => giveUp(project.id, id, draft)}
          />
        )}
      </WordsForm>
    </section>
  );
}
