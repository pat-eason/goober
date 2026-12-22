// The item that is open: what it is, whose it is, all that there is to know
// before deciding, and what can be done about it right here.
//
// An answer goes with the version that is on the screen, and it takes a click on
// its own button. Only a decision has number keys. If somebody else was faster,
// or if it has changed, nothing is answered and it says so.

import type { InboxAnswer, InboxItem } from "@goober/protocol";
import { type MouseEvent, useEffect, useId, useRef, useState } from "react";
import { wordsFor } from "../chat/bars.tsx";
import { ProjectMark } from "../identifiers/marks.tsx";
import {
  marked,
  Name,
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
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { nameOf } from "../tools/names.ts";
import { type Answering, Answers } from "./answers.tsx";
import { Body, useWho } from "./bodies.tsx";
import { answerItem } from "./data/inbox.ts";
import { AskedBy, DecisionBody, useNumbers } from "./decision.tsx";
import { wayTo, wayToQuestion } from "./places.ts";
import { Words } from "./quote.tsx";
import { Since, State } from "./state.tsx";
import type { List } from "./view.ts";
import { CHANGED, done, OVER, TOO_EARLY } from "./words.ts";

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
  useEffect(() => {
    if (turn > 0) focusAfterOpening(frame.current);
  }, [turn]);

  /** What the user was shown first, and what they have tried to answer. */
  const [read] = useState(version);
  const [isTried, setTried] = useState(false);
  const [isEarly, setEarly] = useState(false);
  const held = useWho(heldOf(item));
  const who = held ? plainName(held.agent.name) : "The agent";
  const { busy, problem, run } = useAction("Not answered.");
  const give = (answer: InboxAnswer) => {
    setEarly(false);
    void run(async () => {
      const { isDone, inbox } = await answerItem(item, answer);
      if (!isDone) return setTried(true);
      goOn(id, inbox);
      const { session_id: session, thread_id: thread } = item.about;
      toast({
        text: done(item, answer, who),
        // Nobody goes on because of a decision. This is where one can say so.
        ...(session !== null && {
          link: {
            label: "Open chat",
            href: placeOf.thread(session, thread ?? undefined),
          },
        }),
      });
    });
  };
  const tooEarly = () => {
    setEarly(true);
    announce(TOO_EARLY);
  };
  const answering: Answering = { busy, give, tooEarly };
  const shown = isOver ? { ...item, answers: [] } : item;
  const numbers = useNumbers(block, shown, answering);
  const which = isTried ? "tried" : "read";
  const notice = isOver
    ? OVER[which]
    : version !== read
      ? CHANGED[which]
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
      onKeyDown={numbers.onKeyDown}
    >
      {notice !== undefined && <p className="waiting-notice">{notice}</p>}
      <div className="waiting-block" ref={block}>
        <Heading id={heading} item={item} isOver={isOver} time={time} />
        {note !== null && <p>{note}</p>}
        {"decision" in detail ? (
          <DecisionBody
            item={shown}
            decision={detail.decision}
            answering={answering}
          />
        ) : (
          <Body item={item} />
        )}
      </div>
      {isOver ? (
        <div className="buttons">
          <Button onClick={() => now && goOn(id, now)}>
            Show the next one
          </Button>
        </div>
      ) : (
        <Actions item={item} answering={answering} />
      )}
      {numbers.hint !== undefined && (
        <p className="note waiting-keys">{numbers.hint}</p>
      )}
      {isEarly && <p>{TOO_EARLY}</p>}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </article>
  );
}

/** The agent whose reply is held back, if that is what the item is about. */
const heldOf = ({ detail }: InboxItem): string | null =>
  "spending" in detail ? detail.spending.question.agent_id : null;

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
  const { detail, title } = item;
  const who = useWho(heldOf(item));
  // What there is to answer says more than what kind of thing it is.
  const question =
    "decision" in detail ? (
      <Words of={written(detail.decision.question)} />
    ) : "spending" in detail ? (
      wordsFor(detail.spending.question, who).title
    ) : undefined;
  return (
    <header>
      <div className="waiting-kind">
        <State item={item} isOver={isOver} />
        {question === undefined ? <h3 id={id}>{title}</h3> : <p>{title}</p>}
        <Since since={item.since} time={time} />
      </div>
      {question !== undefined && <h3 id={id}>{question}</h3>}
      <From item={item} />
      {!isOver && <p className="soft">{item.waits}</p>}
    </header>
  );
}

/** Whose it is: the project, the conversation, and for a decision who asked. */
function From({ item }: { item: InboxItem }) {
  const { about, names, detail, project_id } = item;
  const { session_id, thread_id, tool } = about;
  const project = useOne("projects", project_id ?? "");
  const session = useOne("sessions", session_id ?? "");
  const { problem, run } = useAction();
  const isDecision = "decision" in detail;
  const toQuestion = wayToQuestion(item);
  const place =
    names.thread !== null ? (
      <bdi className="name">{marked(names.thread)}</bdi>
    ) : (
      session && <SessionName of={session} quoted />
    );
  return (
    <>
      <p className="soft waiting-from">
        {project && (
          <span className="waiting-project">
            <ProjectMark color={project.color} icon={project.icon} />
            <Name of={project.name} />
          </span>
        )}
        <span>
          {isDecision && <AskedBy decision={detail.decision} />}
          {tool !== null && nameOf(tool)}
          {place && session_id !== null ? (
            <>
              {(isDecision || tool !== null) && " in "}
              <a
                href={placeOf.thread(session_id, thread_id ?? undefined)}
                onClick={(event: MouseEvent) => {
                  if (toQuestion === undefined) return;
                  event.preventDefault();
                  void run(toQuestion);
                }}
              >
                {place}
              </a>
            </>
          ) : (
            isDecision && ", in no session"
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
}: {
  item: InboxItem;
  answering: Answering;
}) {
  const { detail, answers } = item;
  const { busy, problem, run } = useAction();
  const who = useWho(heldOf(item));
  const way = wayTo(item);
  // Where the reason is dealt with, if that is somewhere else.
  const link =
    item.kind === "burst_held" && "spending" in detail
      ? wordsFor(detail.spending.question, who).link
      : undefined;
  const isDecision = "decision" in detail;
  const isMain = answers.length === 0 && link === undefined;
  const go = way && (
    <Button
      weight={isMain || item.kind === "burst_day_limit" ? "main" : "second"}
      busy={busy}
      onClick={() => void run(way.go)}
    >
      {way.label}
    </Button>
  );
  if (isDecision && way === undefined) return null;
  return (
    <>
      <Answers item={item} answering={answering}>
        {link && (
          <ButtonLink weight="main" href={link.href}>
            {link.label}
          </ButtonLink>
        )}
        {go}
      </Answers>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}
