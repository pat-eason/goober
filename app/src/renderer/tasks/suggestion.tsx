// One suggestion, under the message that it came with and in the plan. It is no
// task until the user has said yes to it, and they can do that only once all that
// it says has been on the page. There is a yes for each one and none for several.

import type { Project, SuggestionTarget, Task } from "@goober/protocol";
import {
  type ReactNode,
  type RefObject,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
} from "react";
import { Plain } from "../chat/text/text.tsx";
import { AfterReading } from "../reading/ask.tsx";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { compare, type Piece } from "./data/changes.ts";
import { isChanged, type Words } from "./data/drafts.ts";
import { change } from "./data/lists.ts";
import { setOpened, useOpened } from "./data/opened.ts";
import { drafts, edit, useDrafts, wordsOf } from "./data/writing.ts";
import { focusForm, focusNextSuggestion, focusTask, rootOf } from "./focus.ts";
import { EditForm } from "./form.tsx";
import { Lines, Rest, Source, Title, Warnings } from "./text.tsx";
import { Trouble, useDoing } from "./trouble.tsx";
import { FORM, numberOf, SUGGESTION, TASK } from "./words.ts";

export interface SuggestionProps {
  task: Task;
  project: Project;
  /** The tasks to do, in all plans of the project. */
  all: readonly Task[];
  /** In whose tab this is. Undefined in the list of everything. */
  tab: string | undefined;
  /** Otherwise it can be read. */
  isOpen: boolean;
  /** Its message is right above it, with who wrote it. */
  isUnder?: boolean;
}

/** The task that it is about, as it is now, or why there is nothing to be done. */
function useTarget({ task, all }: SuggestionProps): {
  target?: Task;
  problem?: string;
} {
  const about = task.suggestion?.target;
  if (!about) return {};
  const target = all.find(({ id }) => id === about.task_id);
  if (about.elsewhere) return { problem: SUGGESTION.hasMoved(about.number) };
  // Nothing is changed that a coding tool was asked for.
  return target?.state === "open"
    ? { target }
    : { problem: SUGGESTION.isOver(about.number) };
}

export function SuggestionCard(props: SuggestionProps) {
  const { task, project, tab, isOpen, isUnder = false } = props;
  const { id, revision, suggestion } = task;
  const about = suggestion?.target ?? undefined;
  const kind = about === undefined ? "add" : (suggestion?.kind ?? "add");
  const { target, problem } = useTarget(props);
  const heading = useId();
  const card = useRef<HTMLLIElement>(null);
  const says = useRef<HTMLDivElement>(null);
  const draft = useDrafts(project.id).get(id);
  const isWritten = draft !== undefined && isOpen;
  const isWhole = useWhole(says, `whole/${id}/${revision}`);
  const doing = useDoing(project);

  /** It is answered, and the keyboard goes on with the next one. */
  const answer = async (job: () => Promise<unknown>, undone = "") => {
    const hadIt = card.current?.contains(document.activeElement) ?? false;
    const next = focusNextSuggestion(rootOf(card.current), id);
    if (!(await doing.run(job, undone))) return;
    if (draft && !isChanged(draft)) drafts.forget(project.id, id);
    if (hadIt) next();
  };
  const accept = async (shown: Task) => {
    await change(project.id, () =>
      call("tasks.accept", {
        task_id: id,
        revision: shown.revision,
        // What is beside it on the page, so nothing else can be replaced.
        ...(target ? { replaces_revision: target.revision } : {}),
      }),
    );
    say(kind, about?.number ?? shown.number, isUnder);
  };
  /** For whoever has put it in their own words first. */
  const goesOn = useRef<() => void>(undefined);
  const adds = {
    label: SUGGESTION.saveAndAdd,
    async job(saved: Task) {
      goesOn.current = focusNextSuggestion(rootOf(card.current), id);
      await accept(saved);
    },
    next: () => goesOn.current?.(),
  };
  const skip = () =>
    answer(async () => {
      await change(project.id, () =>
        call("tasks.drop", { task_id: id, revision }),
      );
      toast({ text: SUGGESTION.isSkipped });
    });
  /** The second half of a double click is for something that is gone. */
  const once = (job: () => unknown) => (event: { detail: number }) => {
    if (event.detail <= 1) void job();
  };
  const accepts =
    about === undefined
      ? SUGGESTION.add
      : kind === "replace"
        ? SUGGESTION.replace(about.number)
        : SUGGESTION.dropIt(about.number);
  const isCut = !isWhole && kind === "add";
  return (
    <li
      ref={card}
      className="suggestion"
      data-suggestion={id}
      data-kind={kind}
      tabIndex={-1}
      aria-labelledby={heading}
    >
      <p className="suggestion-title" id={heading}>
        {about === undefined ? (
          <>
            <Title of={task.title} />{" "}
            <span className="task-number">{numberOf(task.number)}</span>
          </>
        ) : kind === "replace" ? (
          SUGGESTION.change(about.number)
        ) : (
          SUGGESTION.takeOff(about.number)
        )}
      </p>
      {isWritten ? (
        <EditForm
          task={task}
          project={project}
          session={tab}
          draft={draft}
          {...(kind === "add" ? { adds } : {})}
        />
      ) : (
        <>
          <div
            ref={says}
            className="suggestion-says"
            data-cut={isCut || undefined}
          >
            {kind === "add" && <Rest of={task} />}
            {kind === "replace" && <Beside now={target} by={task} />}
            {kind === "drop" && <Off target={target} why={task} />}
          </div>
          <Warnings of={task} />
          <Notes task={task} about={about} target={target} problem={problem} />
          {!isUnder || task.source.kind === "user" ? (
            <Source of={task} />
          ) : (
            task.after_reading && (
              <p className="task-soft">
                <AfterReading />
              </p>
            )
          )}
          <Trouble of={doing.failed} project={project} session={tab} />
          {isOpen && (
            <div className="buttons">
              {isCut && (
                <Button
                  onClick={() => {
                    setOpened(`whole/${id}/${revision}`, true);
                    focusTask(rootOf(card.current), id);
                  }}
                >
                  {SUGGESTION.showAll}
                </Button>
              )}
              {problem === undefined && (
                <Button
                  busy={doing.busy}
                  disabled={isCut}
                  onClick={once(() => answer(() => accept(task)))}
                >
                  {accepts}
                </Button>
              )}
              {problem === undefined && kind !== "drop" && (
                <Button
                  weight="quiet"
                  onClick={() => {
                    edit(task, task.plan_session_id);
                    focusForm(rootOf(card.current), id);
                  }}
                >
                  {TASK.edit}
                </Button>
              )}
              <Button weight="quiet" busy={doing.busy} onClick={once(skip)}>
                {SUGGESTION.skip}
              </Button>
              {isCut && (
                <span className="task-soft">{SUGGESTION.addLater}</span>
              )}
            </div>
          )}
        </>
      )}
    </li>
  );
}

/** What came of a yes. Under its message one can see it in the same place. */
function say(
  kind: "add" | "replace" | "drop",
  number: number,
  isUnder: boolean,
) {
  const tell = isUnder ? announce : (text: string) => toast({ text });
  if (kind === "add") tell(FORM.isAdded(number));
  else if (kind === "replace") tell(SUGGESTION.isReplaced(number));
  else toast({ text: TASK.isDropped(number) });
}

/**
 * Whether all of a text has been on the page. One that is cut has not been. A box
 * without any room cuts nothing, and that says nothing either.
 */
function useWhole(text: RefObject<HTMLElement | null>, name: string): boolean {
  const isWhole = useOpened(name);
  useLayoutEffect(() => {
    const box = text.current;
    if (box === null || isWhole) return;
    const look = () => {
      if (box.clientWidth === 0) return;
      const parts = [...box.querySelectorAll(".task-text")];
      // A line more is much more than one pixel, and less is only rounding.
      if (parts.every((it) => it.scrollHeight <= it.clientHeight + 1))
        setOpened(name, true);
    };
    look();
    const sizes = new ResizeObserver(look);
    sizes.observe(box);
    return () => sizes.disconnect();
  });
  return isWhole;
}

/** What to know about it before a yes. */
function Notes({
  task: { suggestion },
  about,
  target,
  problem,
}: {
  task: Task;
  about: SuggestionTarget | undefined;
  target: Task | undefined;
  problem: string | undefined;
}) {
  const named = suggestion?.named_number ?? undefined;
  return (
    <>
      {problem !== undefined && <p className="task-soft">{problem}</p>}
      {about && target && target.revision !== about.revision && (
        <p className="task-soft">{SUGGESTION.hasChanged(about.number)}</p>
      )}
      {named !== undefined && (
        <p className="task-soft">
          {suggestion?.named_elsewhere
            ? SUGGESTION.isNamedElsewhere(named)
            : SUGGESTION.isNamed(named)}
        </p>
      )}
    </>
  );
}

// A change of a task that is there ------------------------------------------------------

const FIELDS: readonly [keyof Words, string][] = [
  ["title", FORM.title],
  ["details", FORM.details],
  ["doneWhen", FORM.doneWhen],
];

/** Both texts, all of them, with what is different marked in each. */
function Beside({ now, by }: { now: Task | undefined; by: Task }) {
  const after = wordsOf(by);
  if (now === undefined)
    return (
      <>
        <Lines>{after.title}</Lines>
        <Rest of={by} />
      </>
    );
  const before = wordsOf(now);
  return (
    <div className="compared">
      {FIELDS.map(([field, name]) => (
        <Sides
          key={field}
          name={name}
          before={before[field]}
          after={after[field]}
        />
      ))}
    </div>
  );
}

function Sides({
  name,
  before,
  after,
}: {
  name: string;
  before: string;
  after: string;
}) {
  const compared = useMemo(() => compare(before, after), [before, after]);
  if (before === after)
    return before === "" ? null : (
      <Side name={SUGGESTION.isSame(name)} isBoth>
        <Plain>{before}</Plain>
      </Side>
    );
  return (
    <>
      <Side name={SUGGESTION.now(name)}>
        {before === "" ? undefined : <Marked of={compared.before} as="del" />}
      </Side>
      <Side name={SUGGESTION.after(name)}>
        {after === "" ? undefined : <Marked of={compared.after} as="ins" />}
      </Side>
    </>
  );
}

function Side({
  name,
  isBoth = false,
  children,
}: {
  name: string;
  /** It is the same in both, so it is there once. */
  isBoth?: boolean;
  children: ReactNode;
}) {
  return (
    <div className="compared-side" data-both={isBoth || undefined}>
      <p className="task-soft">{name}</p>
      {children === undefined ? (
        <p className="task-soft">{SUGGESTION.nothing}</p>
      ) : (
        <p className="task-text" dir="auto">
          {children}
        </p>
      )}
    </div>
  );
}

const Marked = ({
  of,
  as: Mark,
}: {
  of: readonly Piece[];
  as: "del" | "ins";
}) =>
  of.map(({ text, isOther }, at) =>
    isOther ? (
      // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
      <Mark key={at}>
        <Plain>{text}</Plain>
      </Mark>
    ) : (
      // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
      <Plain key={at}>{text}</Plain>
    ),
  );

/** What would go, and why. The reason is all that such a suggestion says. */
function Off({ target, why }: { target: Task | undefined; why: Task }) {
  return (
    <>
      {target && (
        <blockquote>
          <Title of={target.title} />
          <Rest of={target} />
        </blockquote>
      )}
      <div className="task-done-when">
        <p className="task-soft">{SUGGESTION.because}</p>
        <Lines>{wordsOf(why).title}</Lines>
      </div>
    </>
  );
}
