// The item that is open: what it is, whose it is, all that there is to know
// before deciding, and what can be done about it right here.
//
// An answer goes with the version that is on the screen, and it takes a click on
// its own button. Only a decision has number keys. If somebody else was faster,
// or if it has changed, nothing is answered and it says so.

import type { InboxAnswer, InboxItem } from "@goober/protocol";
import {
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { Out, useWordsFor } from "../chat/bars.tsx";
import { isPlain, useNumbers } from "../decisions/answers.tsx";
import { useGoesOn } from "../decisions/goes-on.tsx";
import {
  isNamesake,
  marked,
  plainName,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { useOne } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import {
  announce,
  focusAfterOpening,
  toast,
} from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { useTitleOfRun } from "../workarea/kinds/coding-run.tsx";
import { AfterRun, Changed } from "./after-run.tsx";
import { type Answering, Answers } from "./answers.tsx";
import { Body, useWho } from "./bodies.tsx";
import {
  answerItem,
  dismiss,
  isOfRun,
  putOff,
  takeBack,
} from "./data/inbox.ts";
import { AskedBy, DecisionBody } from "./decision.tsx";
import { DISMISS_KEY, DismissButton } from "./dismiss.tsx";
import { backAt, type Choice } from "./later.ts";
import { LATER_KEY, LaterButton } from "./later-button.tsx";
import { ProjectOf, What } from "./line.tsx";
import { wayTo, wayToQuestion } from "./places.ts";
import { Said } from "./quote.tsx";
import { Since, State } from "./state.tsx";
import { type List, showAgain } from "./view.ts";
import {
  asks,
  CHANGED,
  dismissed,
  done,
  goesOnWithIt,
  OVER,
  TOO_EARLY,
  titleOf,
  UNDER_LATER,
} from "./words.ts";

export function OpenItem({
  item,
  isOver,
  list,
  time,
}: {
  item: InboxItem;
  isOver: boolean;
  list: List;
  /** For how long it has waited. */
  time: number;
}) {
  const { id, version, detail, note } = item;
  const { turn, goOn, now } = list;
  const heading = useId();
  const frame = useRef<HTMLElement>(null);
  const block = useRef<HTMLDivElement>(null);
  const laterButton = useRef<HTMLButtonElement>(null);
  const dismissButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (turn > 0) focusAfterOpening(frame.current);
  }, [turn]);

  /** What the user was shown first, and what they have done with it since. */
  const [read] = useState(version);
  const [did, setDid] = useState<"read" | "tried" | "later" | "dismissed">(
    "read",
  );
  const [isEarly, setEarly] = useState(false);
  const held = useWho(heldOf(item));
  const who = held ? plainName(held.agent.name) : "The agent";
  const answered = useAction("Not answered.");
  const waited = useAction("Not put off.");
  const left = useAction("Not dismissed.");
  const problem = answered.problem ?? waited.problem ?? left.problem;
  const busy = answered.busy || waited.busy || left.busy;
  const project = useOne("projects", item.project_id ?? "");
  const decision = "decision" in detail ? detail.decision : undefined;
  const going = useGoesOn(decision);
  const lead = going?.agent;
  const give = (answer: InboxAnswer) => {
    setEarly(false);
    void answered.run(async () => {
      const { isDone, inbox } = await answerItem(item, answer, lead);
      if (!isDone) return setDid("tried");
      goOn(id, inbox);
      const { session_id: session, thread_id: thread } = item.about;
      toast({
        text:
          going && lead !== undefined
            ? `${done(item, answer, who)} ${goesOnWithIt(going.name)}`
            : done(item, answer, who),
        // Where somebody goes on, or can be asked to.
        ...(session !== null && {
          link: {
            label: "Open chat",
            href: placeOf.thread(session, thread ?? undefined),
          },
        }),
      });
    });
  };
  const wait = (item: InboxItem, { until }: Choice) => {
    setEarly(false);
    void waited.run(async () => {
      const { isDone, inbox } = await putOff(item, until);
      if (!isDone) return setDid("later");
      goOn(id, inbox);
      toast({
        text: `${backAt(until, Date.now())}. ${UNDER_LATER}`,
        undo: async () => {
          await takeBack(item);
          showAgain(id);
        },
      });
    });
  };
  const leave = () =>
    void left.run(async () => {
      const { count, inbox } = await dismiss([item]);
      if (count === 0) return setDid("dismissed");
      goOn(id, inbox);
      toast({ text: dismissed(project && plainName(project.name)) });
    });
  const tooEarly = () => {
    setEarly(true);
    announce(TOO_EARLY);
  };
  const answering: Answering = { busy, give, tooEarly };
  const shown = isOver ? { ...item, answers: [] } : item;
  const numbers = useNumbers(block, {
    what: `${id} ${version}`,
    offered: shown.answers.filter(({ answer }) => typeof answer === "object")
      .length,
    goesOn: lead === undefined ? undefined : going?.name,
    decision,
    busy,
    choose: (choose) => give({ choose }),
    tooEarly,
  });
  const onKeyDown = (event: KeyboardEvent) => {
    // In the menu on top of it the keys are the menu's.
    if (event.target instanceof Element && event.target.closest("[popover]"))
      return;
    for (const [key, button] of [
      [LATER_KEY, laterButton.current],
      [DISMISS_KEY, dismissButton.current],
    ] as const)
      if (isPlain(event, key) && button) {
        event.preventDefault();
        if (!event.repeat) button.click();
        return;
      }
    numbers.onKeyDown(event);
  };
  const notice = isOver
    ? OVER[did]
    : version !== read
      ? CHANGED[did]
      : undefined;
  useEffect(() => {
    if (notice !== undefined) announce(notice);
  }, [notice]);
  useEffect(() => {
    // The button that had the keyboard is gone with what it was for.
    if (isOver && document.activeElement === document.body)
      frame.current?.focus();
  }, [isOver]);

  return (
    <article
      ref={frame}
      className="waiting-item"
      data-item={id}
      data-kind={item.kind}
      data-over={isOver || undefined}
      aria-labelledby={heading}
      tabIndex={-1}
      onKeyDown={onKeyDown}
    >
      {notice !== undefined && <p className="waiting-notice">{notice}</p>}
      <div className="waiting-block" ref={block}>
        <Heading id={heading} item={item} isOver={isOver} time={time} />
        {note !== null && <p>{note}</p>}
        {"decision" in detail ? (
          <DecisionBody
            item={shown}
            decision={detail.decision}
            going={going}
            answering={answering}
          />
        ) : (
          <Body item={item} isTitled />
        )}
        {"run" in detail && !isOver && <Changed item={item} />}
      </div>
      {isOver ? (
        <div className="buttons">
          <Button onClick={() => now && goOn(id, now)}>
            {now?.items.length === 0 ? "Close" : "Show the next one"}
          </Button>
        </div>
      ) : (
        <Actions item={item} answering={answering}>
          {numbers.hint !== undefined && (
            <p className="note waiting-keys">{numbers.hint}</p>
          )}
          {isOfRun(item) && (
            <DismissButton ref={dismissButton} busy={busy} dismiss={leave} />
          )}
          {item.can_wait !== null && (
            <LaterButton
              ref={laterButton}
              item={item}
              wait={item.can_wait}
              busy={busy}
              choose={wait}
            />
          )}
        </Actions>
      )}
      {isEarly && !isOver && <p>{TOO_EARLY}</p>}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </article>
  );
}

/** The agent whose reply is held back, if that is what the item is about. */
const heldOf = ({ detail }: InboxItem): string | null =>
  "spending" in detail ? detail.spending.question.agent_id : null;

/** What the conversation says about that. */
const useHeld = (item: InboxItem) =>
  useWordsFor(
    "spending" in item.detail ? item.detail.spending.question : undefined,
    useWho(heldOf(item)),
  );

/** What it is in one line, where it is from, and what waits because of it. */
function Heading({
  id,
  item,
  isOver,
  time,
}: {
  id: string;
  item: InboxItem;
  isOver: boolean;
  time: number;
}) {
  const { detail } = item;
  // What a coding tool asks says that it waits as well.
  const asked = "question" in detail ? detail.question.question : undefined;
  const isAsked = asked !== undefined && asked.text !== null;
  const title = isAsked ? asks(item.about.tool, asked.about) : titleOf(item);
  const held = useHeld(item);
  // Which of several it is, of one tool in one project.
  const work = useTitleOfRun(item.about.run_id) ?? "";
  // What there is to answer says more than what kind of thing it is.
  const question =
    "decision" in detail ? (
      <Said of={written(detail.decision.question)} />
    ) : (
      held?.title
    );
  return (
    <header>
      <div className="waiting-kind">
        <State item={item} isOver={isOver} />
        {question === undefined ? (
          <h3 id={id}>
            <What title={title} about={work} />
          </h3>
        ) : (
          <p>{title}</p>
        )}
        <Since since={item.since} time={time} />
      </div>
      {question !== undefined && <h3 id={id}>{question}</h3>}
      <From item={item} />
      {/* Nothing waits for a tool that is over, and the heading of its group says so. */}
      {!isOver && !("run" in detail) && !isAsked && (
        <p className="soft">{held?.waits ?? item.waits}</p>
      )}
    </header>
  );
}

/** Whose it is: the project, the conversation, and for a decision who asked. */
function From({ item }: { item: InboxItem }) {
  const { about, names, detail, project_id } = item;
  const { session_id, thread_id, tool } = about;
  const session = useOne("sessions", session_id ?? "");
  const { problem, run } = useAction();
  const isDecision = "decision" in detail;
  const toQuestion = wayToQuestion(item);
  const project = useOne("projects", project_id ?? "");
  // Then the name of the project leads there, and is not said twice.
  const isItself = names.thread === null && isNamesake(session, project);
  const place =
    names.thread !== null ? (
      <bdi className="name">{marked(names.thread)}</bdi>
    ) : (
      session && !isItself && <SessionName of={session} quoted />
    );
  const wayThere = session_id !== null && {
    href: placeOf.thread(session_id, thread_id ?? undefined),
    onClick(event: MouseEvent) {
      if (toQuestion === undefined) return;
      event.preventDefault();
      void run(toQuestion);
    },
  };
  return (
    <>
      <p className="soft waiting-from">
        {isItself && wayThere ? (
          <a {...wayThere}>
            <ProjectOf id={project_id} />
          </a>
        ) : (
          <ProjectOf id={project_id} />
        )}
        <span>
          {isDecision && <AskedBy decision={detail.decision} />}
          {place && wayThere ? (
            <>
              {isDecision ? " in " : tool !== null && "In "}
              <a {...wayThere}>{place}</a>
            </>
          ) : (
            isDecision &&
            session_id === null &&
            (detail.decision.session_id === null
              ? ", in no session"
              : ", in a thread that you let go")
          )}
          {isDecision && "."}
        </span>
      </p>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}

/** Everything that can be done about it, with where else it can be done. */
function Actions({
  item,
  answering,
  children,
}: {
  item: InboxItem;
  answering: Answering;
  /** What is no answer, at the end of the row. */
  children: ReactNode;
}) {
  const { detail, answers } = item;
  const { busy, problem, run } = useAction();
  const held = useHeld(item);
  const way = wayTo(item);
  // Where the reason is dealt with, if that is somewhere else.
  const isHeld = item.kind === "burst_held";
  const link = isHeld || item.kind === "plan_used_up" ? held?.link : undefined;
  const isDecision = "decision" in detail;
  const isMain = answers.length === 0 && link === undefined;
  const go =
    "run" in detail ? (
      <AfterRun item={item} />
    ) : (
      way && (
        <Button
          weight={isMain || item.kind === "burst_day_limit" ? "main" : "second"}
          busy={busy}
          onClick={() => void run(way.go)}
        >
          {way.label}
        </Button>
      )
    );
  // Each answer of a decision has its button beside it.
  if (isDecision)
    return (
      <>
        <div className="buttons">
          {way && (
            <Button weight="quiet" busy={busy} onClick={() => void run(way.go)}>
              {way.label}
            </Button>
          )}
          {children}
        </div>
        {problem !== undefined && <Problem>{problem}</Problem>}
      </>
    );
  return (
    <>
      <Answers item={item} answering={answering}>
        {link && <Out way={link} weight={isHeld ? "main" : "second"} />}
        {go}
        {children}
      </Answers>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}
