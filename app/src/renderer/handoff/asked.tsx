// What a build was asked for, to read it again: at the end of the plan each of
// them has a line, and its own page is another state of the same tab. A task and
// the tab of the build lead there too.
//
// It says what the words were then. What became of a task since is what the user
// has said of it, and never what a tool did.

import type {
  AskedTask,
  CodingRun,
  RunDecision,
  RunKickoff,
  Task,
} from "@goober/protocol";
import {
  type ComponentProps,
  type ReactNode,
  useId,
  useMemo,
  useState,
} from "react";
import { Coded } from "../chat/text/text.tsx";
import { Name, written } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import { Button } from "../settings/parts/parts.tsx";
import { useTasks } from "../tasks/data/lists.ts";
import { Rest, Title } from "../tasks/text.tsx";
import { numberOf } from "../tasks/words.ts";
import { areRunsKnown, goesOn, useRuns } from "../workarea/data/runs.ts";
import { BackIcon } from "../workarea/plan/everything.tsx";
import type { HandoffStep } from "../workarea/plan/parts.ts";
import {
  type Build,
  type Handed,
  useAskedFor,
  useBuilds,
} from "./data/asked.ts";
import { piecesOf } from "./data/pieces.ts";
import { showRun } from "./start.ts";
import { WholeText } from "./text.tsx";
import {
  AFTER,
  ASKED,
  askedFor,
  DOCUMENT,
  handedOff,
  ofTask,
  PAGE,
  sentAt,
  show,
  startedAt,
  startedWithout,
  toolAt,
} from "./words.ts";
import "../tasks/tasks.css";
import "./handoff.css";

/** The way to it, from wherever it is. It is in the plan that was handed off. */
const addressOf = ({ run, text }: Build): string =>
  placeOf.askedFor(text.session ?? run.session_id ?? "", run.id);

/** One run can have got several. */
const keyOf = ({ run, text }: Build): string => text.send ?? run.id;

// At the end of the plan -----------------------------------------------------------

/** So many are there to see before somebody asks for the rest. */
const FEW = 5;

export const Started: NonNullable<HandoffStep["Started"]> = ({
  session: { id },
}) => {
  const heading = useId();
  const here = useMemo(() => [id], [id]);
  const builds = useBuilds(here) ?? [];
  const [isAll, setAll] = useState(false);
  if (builds.length === 0) return null;
  const shown = isAll ? builds : builds.slice(0, FEW);
  return (
    <section className="plan-part" aria-labelledby={heading}>
      <header className="plan-part-head">
        <h3 id={heading}>
          {ASKED.title}{" "}
          <span className="plan-count">
            {builds.length.toLocaleString("en")}
          </span>
        </h3>
      </header>
      <ul className="handoff-builds">
        {shown.map((build) => (
          <li key={keyOf(build)}>
            <a className="plan-link" href={addressOf(build)}>
              {toolAt(build.run, build.at, Date.now())}
            </a>
            <span className="task-soft">
              {inShort(build.text)}{" "}
              {goesOn(build.run) ? AFTER.works : AFTER.ended}
            </span>
          </li>
        ))}
      </ul>
      {shown.length < builds.length && (
        <Button weight="quiet" onClick={() => setAll(true)}>
          {ASKED.all(builds.length)}
        </Button>
      )}
    </section>
  );
};

const inShort = ({ kickoff, decisions }: Handed): string =>
  askedFor(kickoff.tasks.length, decisions.length, kickoff.document !== null);

/** In an opened task. Nothing for one that no tool was asked for. */
export const OfTask: NonNullable<HandoffStep["OfTask"]> = ({ task }) => {
  const { id, plan_session_id: plan, session_id: from } = task;
  // It can have been moved to another plan since.
  const sessions = useMemo(
    () => [...new Set([plan, from])].filter((it) => it !== null),
    [plan, from],
  );
  const builds = useBuilds(sessions)?.filter(({ text: { kickoff } }) =>
    kickoff.tasks.some(({ task_id }) => task_id === id),
  );
  return builds?.map((build) => (
    <p key={keyOf(build)} className="task-soft">
      {ofTask(build.run, build.at, Date.now())}{" "}
      <a className="plan-link" href={addressOf(build)}>
        {AFTER.text}
      </a>
    </p>
  ));
};

// All of it ---------------------------------------------------------------------------

type PageProps = ComponentProps<NonNullable<HandoffStep["Asked"]>>;

export function AskedPage({ run: id, session, project, back }: PageProps) {
  const run = useRuns().get(id);
  const known = useAskedFor(id);
  const isGone = known?.is === "gone" || (areRunsKnown() && run === undefined);
  const [last, ...before] = known?.is === "asked" ? known.texts : [];
  const whole = (text: Handed) => (
    <Whole
      of={text}
      isBefore={text !== last}
      session={text.session ?? run?.session_id ?? session.id}
      project={project.id}
    />
  );
  return (
    <>
      <header className="plan-header">
        <button type="button" className="plan-link plan-back" onClick={back}>
          <BackIcon />
          <span>{PAGE.back}</span>
        </button>
        <h2 tabIndex={-1}>
          {run && known?.is === "asked" ? handedOff(run.tool) : AFTER.text}
        </h2>
        {run && !isGone && (
          <p className="plan-covers">
            {whenOf(run, last)} {goesOn(run) ? AFTER.works : AFTER.ended}{" "}
            <button
              type="button"
              className="plan-link"
              onClick={() => void showRun(run)}
            >
              {show(run.tool)}
            </button>
          </p>
        )}
      </header>
      {isGone && <Note>{ASKED.gone}</Note>}
      {!isGone && known === undefined && <Note>{ASKED.looking}</Note>}
      {!isGone && known?.is === "nothing" && <Note>{ASKED.nothing}</Note>}
      {!isGone && last && whole(last)}
      {!isGone && run && before.length > 0 && (
        <Section title={ASKED.before}>
          <ul className="handoff-asked">
            {before.map((text) => (
              <Before key={text.send ?? run.id} run={run} text={text}>
                {whole(text)}
              </Before>
            ))}
          </ul>
        </Section>
      )}
    </>
  );
}

const whenOf = (run: CodingRun, text: Handed | undefined): string =>
  text?.at === undefined
    ? startedAt(run, Date.now())
    : sentAt(text.at, Date.now());

/** In one line until somebody wants to read it. */
function Before({
  run,
  text,
  children,
}: {
  run: CodingRun;
  text: Handed;
  children: ReactNode;
}) {
  const [isOpen, setOpen] = useState(false);
  return (
    <li>
      <button
        type="button"
        className="plan-link"
        aria-expanded={isOpen}
        onClick={() => setOpen(!isOpen)}
      >
        {whenOf(run, text)}
      </button>
      <span className="task-soft">{inShort(text)}</span>
      {isOpen && children}
    </li>
  );
}

const Note = ({ children }: { children: ReactNode }) => (
  <p className="handoff-note" role="status">
    {children}
  </p>
);

function Whole({
  of: { send, kickoff, decisions },
  isBefore,
  session,
  project,
}: {
  of: Handed;
  /** It is a part of the list of those, and the last one has the same parts. */
  isBefore: boolean;
  /** In whose plan this is. */
  session: string;
  project: string;
}) {
  const { text, tasks, start, document } = kickoff;
  const without = startedWithout(kickoff, send !== undefined);
  const isWhole = text !== null;
  // What has changed since is told of each. Of the others all is in the text.
  const told = isWhole
    ? decisions.filter(({ since }) => since !== "same")
    : decisions;
  return (
    <div className="handoff-again">
      {start === "unknown" && <Note>{ASKED.unknown}</Note>}
      {without !== undefined && <Note>{without}</Note>}
      {document && (
        <Note>
          {ASKED.document}{" "}
          {/* It leads to how it is now. What it said then is below. */}
          <a
            className="plan-link"
            href={placeOf.document(session, document.id)}
          >
            <Name of={document.title} />
          </a>
          , {DOCUMENT.version(document.version)}.
        </Note>
      )}
      {!isWhole && <Note>{ASKED.notWhole}</Note>}
      {tasks.length > 0 && (
        <Section title={ASKED.tasks(tasks.length)} isInner={isBefore}>
          <ol className="handoff-asked">
            {tasks.map((task) => (
              <OneTask
                key={task.task_id}
                of={task}
                project={project}
                isWhole={isWhole}
                start={start}
              />
            ))}
          </ol>
        </Section>
      )}
      {told.length > 0 && (
        <Section title={ASKED.decisions(decisions.length)} isInner={isBefore}>
          <ul className="handoff-asked">
            {told.map((decision) => (
              <OneDecision key={decision.id} of={decision} />
            ))}
          </ul>
        </Section>
      )}
      {isWhole && (
        <Section title={ASKED.whole} isInner={isBefore}>
          <p className="handoff-from">
            {send === undefined ? AFTER.lead : AFTER.leadSent}{" "}
            {kickoff.purged && ASKED.someDeleted}
          </p>
          <TextThen text={text} tasks={tasks.length} />
        </Section>
      )}
    </div>
  );
}

function Section({
  title,
  isInner = false,
  children,
}: {
  title: string;
  isInner?: boolean;
  children: ReactNode;
}) {
  const heading = useId();
  if (isInner)
    return (
      <div className="handoff-what">
        <h4>{title}</h4>
        {children}
      </div>
    );
  return (
    <section className="handoff-what" aria-labelledby={heading}>
      <header className="plan-part-head">
        <h3 id={heading}>{title}</h3>
      </header>
      {children}
    </section>
  );
}

function TextThen({ text, tasks }: { text: string; tasks: number }) {
  const pieces = useMemo(() => piecesOf(text, tasks), [text, tasks]);
  return <WholeText pieces={pieces} />;
}

const NOW: Partial<Record<Task["state"], string>> = {
  open: ASKED.isOpen,
  done: ASKED.isDone,
  dropped: ASKED.isDropped,
};

function OneTask({
  of,
  project,
  isWhole,
  start,
}: {
  of: AskedTask;
  project: string;
  /** Its words are in the text below. */
  isWhole: boolean;
  start: RunKickoff["start"];
}) {
  const { task_id: id, number, title, revision, state } = of;
  const now = useTasks(project)?.tasks.find((task) => task.id === id);
  // Before it has begun they are as open as they were.
  const became = start === "started" ? NOW[state] : undefined;
  const isChanged = now !== undefined && now.revision > revision;
  return (
    <li>
      <p>
        <span className="task-number">{numberOf(number)}</span>{" "}
        <Title of={title} />
      </p>
      {!isWhole && title !== "purged" && (
        <Rest of={{ title, details: of.details, done_when: of.done_when }} />
      )}
      {(became || isChanged) && (
        <p className="task-soft">
          {became} {isChanged && ASKED.saysMore}
        </p>
      )}
    </li>
  );
}

function OneDecision({
  of: { question, answer, answer_now: now, since },
}: {
  of: RunDecision;
}) {
  return (
    <li>
      <p className="task-title">
        <Coded>{textOf(question)}</Coded>
      </p>
      {answer === null ? (
        <p className="task-soft">{ASKED.wasOpen}</p>
      ) : (
        <p className="task-text" dir="auto">
          <Coded>{textOf(answer)}</Coded>
        </p>
      )}
      {since !== "same" && (
        <p className="task-soft">
          {now === null ? (
            ASKED.hasChanged
          ) : (
            <>
              {since === "decided" ? ASKED.decidedSince : ASKED.changedTo}{" "}
              <bdi>{textOf(now)}</bdi>
            </>
          )}
        </p>
      )}
    </li>
  );
}

const textOf = (text: RunDecision["question"]): string =>
  text === "purged" ? ASKED.deleted : written(text);
