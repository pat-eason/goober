// A decision where somebody comes across it: under the message that asked, and in
// the plan. An open one shows all that there is to know, and is answered with one
// click. One that is decided is what was decided, and opens to be changed.
//
// It is the same card in every place, so nobody has to find out twice what a
// button does. Nothing here has the keyboard by itself.

import { DECISION_LIMITS, type Decision, type Session } from "@goober/protocol";
import {
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";
import { plainName, written } from "../identifiers/names.tsx";
import { AnswerButton, type Answering } from "../inbox/answers.tsx";
import { putOff, takeBack, useInbox } from "../inbox/data/inbox.ts";
import { backAt, untilAt } from "../inbox/later.ts";
import { LATER_KEY, LaterButton } from "../inbox/later-button.tsx";
import { Words } from "../inbox/quote.tsx";
import { CHANGED, TOO_EARLY, UNDER_LATER } from "../inbox/words.ts";
import { type AgentEntry, useAll, useOne } from "../nav/data/workspace.ts";
import { AfterReading } from "../reading/ask.tsx";
import { announce, dismiss, toast } from "../settings/parts/messages.ts";
import {
  Button,
  Problem,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import { WaitingDot } from "../shell/icons.tsx";
import { setOpened, useOpened } from "../tasks/data/opened.ts";
import { momentOf } from "../tasks/when.ts";
import {
  AnswerList,
  isPlain,
  Opinion,
  useNumbers,
  Writer,
} from "./answers.tsx";
import {
  answer,
  answerAnew,
  type Choice,
  drop,
  reopen,
} from "./data/decisions.ts";
import { useOwnText, write } from "./data/own.ts";
import { usePrice } from "./data/price.ts";
import { nameIn } from "./way.ts";
import {
  AGAIN,
  CARD,
  DONE,
  goesOn,
  LINE,
  NOW,
  nameOf,
  OWN,
  priceOf,
  STALE,
  WAYS,
} from "./words.ts";
import "../inbox/inbox.css";
import "./decisions.css";

/** Whether it has all of its words. A deleted one can't be answered. */
const isWhole = ({ question, answers }: Decision): boolean =>
  question !== "purged" && answers.every(({ text }) => text !== "purged");

export function DecisionCard({
  decision,
  isOpen,
  place,
  isFolded = false,
  ways,
}: {
  decision: Decision;
  /** Whether anything can be done here. A closed project can only be read. */
  isOpen: boolean;
  /**
   * "plan", or the message that it is under. Each place remembers for itself
   * whether it was opened.
   */
  place: string;
  /** Not opened by itself, also when it waits: it is somewhere else as well. */
  isFolded?: boolean;
  /** What else can be done with it in this place, at the end of its line. */
  ways?: ReactNode;
}) {
  const { id, state, later } = decision;
  const isWaiting = state === "open" && later === null;
  // By itself only what waits is open. Once it doesn't, that begins anew.
  const name = nameIn(place, id, isWaiting ? "waits" : state);
  const isOther = useOpened(name);
  const isOpened = isOther !== (isWaiting && !isFolded);
  const frame = useRef<HTMLElement>(null);
  /** What the keys do while it is opened. The keyboard can be on the frame. */
  const keys = useRef<(event: KeyboardEvent) => void>(undefined);
  const [notice, setNotice] = useState<string>();
  const toggle = () => setOpened(name, !isOther);
  /** The button that was pressed is gone after it, and the card is still there. */
  const settle = (words: string | undefined) => {
    setNotice(words);
    requestAnimationFrame(() => {
      const { activeElement: now } = document;
      if (now === null || now === document.body)
        frame.current?.focus({ preventScroll: true });
    });
  };
  if (!isWhole(decision))
    return <p className="decision-gone purged">{NOW.deleted}</p>;
  return (
    <section
      ref={frame}
      className="decision"
      data-decision={id}
      data-state={isWaiting ? "waits" : state}
      data-place={place === "plan" ? place : undefined}
      data-opened={(isOpened && isOpen) || undefined}
      aria-label={nameOf(decision.number)}
      tabIndex={-1}
      onKeyDown={(event) => keys.current?.(event)}
    >
      {notice !== undefined && <p className="waiting-notice">{notice}</p>}
      {isOpened && isOpen ? (
        <Opened
          decision={decision}
          isWaiting={isWaiting}
          canClose={isFolded || !isWaiting}
          isTold={notice !== undefined}
          close={toggle}
          settle={settle}
          keys={keys}
        />
      ) : (
        <Line
          decision={decision}
          isOpen={isOpen}
          place={place}
          open={() => {
            toggle();
            settle(undefined);
          }}
          settle={settle}
          ways={ways}
        />
      )}
    </section>
  );
}

// Closed ---------------------------------------------------------------------------

function Line({
  decision,
  isOpen,
  place,
  open,
  settle,
  ways,
}: {
  decision: Decision;
  isOpen: boolean;
  /** Under the message that asked, who asked is right above it. */
  place: string;
  open: () => void;
  settle: (words?: string) => void;
  ways: ReactNode;
}) {
  const { state, decided, answers, question } = decision;
  const { busy, problem, run } = useAction("Not changed.");
  const counts = answers.find(({ position }) => position === decided?.position);
  const again = () =>
    void run(async () => {
      const isDone = await reopen(decision);
      if (isDone) announce(DONE.reopened);
      settle(isDone ? undefined : STALE);
    });
  return (
    <>
      <div className="decision-line">
        <div className="decision-what">
          {place === "plan" ? (
            <p className={state === "open" ? undefined : "soft"}>
              <Words of={written(question)} />
            </p>
          ) : (
            <p className="note">
              {wordOf(decision)}: <Words of={written(question)} />
            </p>
          )}
          {state === "decided" && counts && (
            <p className="decision-answer">
              <Words of={written(counts.text)} />
            </p>
          )}
          {place === "plan" && <About of={decision} />}
        </div>
        <div className="decision-ways">
          {isOpen &&
            (state === "dropped" ? (
              <Button weight="quiet" busy={busy} onClick={again}>
                {WAYS.reopen}
              </Button>
            ) : (
              <Button weight="quiet" onClick={open}>
                {state === "open" ? WAYS.answer : WAYS.change}
              </Button>
            ))}
          {ways}
        </div>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}

/** What there is to know of one in the plan, where many of them stand. */
function About({
  of: { number, state, asked_by, decided, later, set_aside },
}: {
  of: Decision;
}) {
  const waits = state === "open" && later === null;
  const until = later?.until ?? undefined;
  return (
    <p className="note decision-about">
      {waits && <WaitingDot />}
      <span>
        {nameOf(number)}.{" "}
        {asked_by.kind === "user" ? (
          LINE.own
        ) : (
          <>
            <Writer of={asked_by} /> {state === "open" ? LINE.asks : LINE.asked}
          </>
        )}
        {state === "decided" &&
          ` ${LINE.decided(momentOf(decided?.at ?? 0, Date.now()))}`}
        {state === "dropped" && set_aside && ` ${NOW.letGo}.`}
        {later !== null &&
          ` ${LINE.put(until === undefined ? until : untilAt(until, Date.now()))}`}
      </span>
    </p>
  );
}

function wordOf({ state, later, set_aside }: Decision): string {
  if (state === "decided") return NOW.decided;
  if (state === "dropped") return set_aside ? NOW.letGo : NOW.dropped;
  if (later === null) return NOW.waits;
  const { until } = later;
  return NOW.later(until === null ? undefined : untilAt(until, Date.now()));
}

// Opened ---------------------------------------------------------------------------

function Opened({
  decision,
  isWaiting,
  canClose,
  isTold,
  close,
  settle,
  keys,
}: {
  decision: Decision;
  isWaiting: boolean;
  /** Somebody has opened it, so they can close it again. */
  canClose: boolean;
  /** What became of the last click is above it, and says enough. */
  isTold: boolean;
  close: () => void;
  settle: (words?: string) => void;
  keys: RefObject<((event: KeyboardEvent) => void) | undefined>;
}) {
  const { id, revision, state, question, asked_by, answers, decided } =
    decision;
  const heading = useId();
  const block = useRef<HTMLDivElement>(null);
  const own = useOwnText(id);
  const helper = useGoesOn(decision);
  const [lets, setLets] = useState(false);
  const [isEarly, setEarly] = useState(false);
  const { busy, problem, run } = useAction("Not changed.");
  /** What the user has begun to read can be another question by now. */
  const [read] = useState(revision);
  const isOther = revision !== read && !isTold;
  useEffect(() => {
    if (isOther) announce(CHANGED.read);
  }, [isOther]);
  const isAgain = state === "decided";
  const lead = lets && !isAgain ? helper?.agent.id : undefined;

  const choose = (choice: Choice) => {
    setEarly(false);
    void run(async () => {
      const isDone = isAgain
        ? await answerAnew(decision, choice)
        : await answer(decision, choice, lead);
      if (!isDone) return settle(CHANGED.tried);
      write(id, undefined);
      if (isAgain) close();
      // It can offer to undo what this has just overtaken.
      dismiss();
      announce("position" in choice ? DONE.chosen(choice.position) : DONE.own);
      settle();
    });
  };
  const tooEarly = () => {
    setEarly(true);
    announce(TOO_EARLY);
  };
  const answering: Answering = {
    busy,
    give: (given) => {
      if (typeof given === "object") choose({ position: given.choose });
    },
    tooEarly,
  };
  const what = `${id} ${revision} ${state}`;
  // A key that decides never spends, and it never changes what is decided.
  const numbers = useNumbers(block, {
    what,
    offered: isAgain || lead !== undefined ? 0 : answers.length,
    decision,
    busy,
    choose: (position) => choose({ position }),
    tooEarly,
  });
  const say = (job: Promise<boolean>, words: string) =>
    void run(async () => {
      const isDone = await job;
      if (isDone) {
        dismiss();
        announce(words);
      }
      settle(isDone ? undefined : STALE);
    });
  const onKeyDown = useEffectEvent((event: KeyboardEvent) => {
    if (event.target instanceof Element && event.target.closest("[popover]"))
      return;
    numbers.onKeyDown(event);
    if (event.repeat || !isPlain(event, LATER_KEY)) return;
    const later = event.currentTarget.querySelector("[data-later]");
    if (later instanceof HTMLButtonElement) later.click();
  });
  useEffect(() => {
    keys.current = (event) => onKeyDown(event);
    return () => {
      keys.current = undefined;
    };
  }, [keys]);
  return (
    <div className="decision-open">
      {isOther && <p className="waiting-notice">{CHANGED.read}</p>}
      <div className="waiting-block" ref={block}>
        <header>
          <p className="decision-kind">
            {isWaiting && <WaitingDot />}
            <span className="soft">
              {asked_by.kind === "user" ? (
                CARD.own
              ) : (
                <>
                  <Writer of={asked_by} /> {isAgain ? CARD.asked : CARD.asks}
                </>
              )}
              {decision.after_reading && <AfterReading goesOn />}
            </span>
          </p>
          <h3 id={heading}>
            <Words of={written(question)} />
          </h3>
        </header>
        <AnswerList
          decision={decision}
          chosen={isAgain ? decided?.position : undefined}
          button={(position) =>
            isAgain && position === decided?.position ? (
              <span className="note decision-yours">{CARD.yours}</span>
            ) : (
              <AnswerButton
                what={what}
                answer={{ choose: position }}
                answering={answering}
              >
                {isAgain ? CARD.instead(position) : CARD.choose(position)}
              </AnswerButton>
            )
          }
        />
        <Opinion of={decision} isShort />
      </div>
      {own !== undefined && (
        <OwnAnswer
          text={own}
          busy={busy}
          onText={(text) => write(id, text)}
          give={() => choose({ own_text: own.trim() })}
          cancel={() => {
            write(id, undefined);
            settle();
          }}
        />
      )}
      {!isAgain && helper && (
        <label className="decision-lets">
          <input
            type="checkbox"
            checked={lets}
            onChange={({ target }) => setLets(target.checked)}
          />
          <span>
            {goesOn(plainName(helper.agent.name))}
            {helper.price && (
              <span className="note">{priceOf(helper.price)}</span>
            )}
          </span>
        </label>
      )}
      <div className="buttons decision-buttons">
        {own === undefined && (
          <Button weight="quiet" onClick={() => write(id, "")}>
            {WAYS.own}
          </Button>
        )}
        {isAgain && (
          <Button
            weight="quiet"
            busy={busy}
            onClick={() => say(reopen(decision), DONE.reopened)}
          >
            {WAYS.reopen}
          </Button>
        )}
        <Button
          weight="quiet"
          busy={busy}
          onClick={() => say(drop(decision), DONE.dropped)}
        >
          {WAYS.drop}
        </Button>
        {canClose && (
          <Button
            weight="quiet"
            onClick={() => {
              close();
              settle();
            }}
          >
            {WAYS.close}
          </Button>
        )}
        {isWaiting && <Later of={decision} busy={busy} settle={settle} />}
      </div>
      <p className="note decision-told">
        <Told decision={decision} isAgain={isAgain} />
        {numbers.hint !== undefined && (
          <span className="decision-keys"> {numbers.hint}</span>
        )}
      </p>
      {isEarly && <p>{TOO_EARLY}</p>}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

/** Who can reply to it, and what that costs at most. */
function useGoesOn(decision: Decision) {
  const { session_id, thread_id, asked_by, thread_status } = decision;
  const session = useOne("sessions", session_id ?? "");
  const agents = useAll("agents");
  const isThere =
    session?.state === "open" &&
    (thread_id === null || thread_status === "open");
  const id = isThere ? replier(session, asked_by.agent_id, agents) : undefined;
  const agent = agents.get(id ?? "");
  const price = usePrice(decision.id, agent?.id);
  return agent && { agent, price };
}

/** Whoever asked, or whoever answers there when nobody is named. */
function replier(
  { agents: here, lead }: Session,
  asked: string | null,
  agents: ReadonlyMap<string, AgentEntry>,
): string | undefined {
  const canReply = (id: string | null) =>
    id !== null && here.includes(id) && agents.get(id)?.archived === false;
  return [asked, lead, ...here].find(canReply) ?? undefined;
}

/** Who hears of it. Nothing that isn't certain is said. */
function Told({
  decision: { session_id, set_aside, thread_status, builds },
  isAgain,
}: {
  decision: Decision;
  isAgain: boolean;
}): string {
  const session = useOne("sessions", session_id ?? "");
  const agents = useAll("agents");
  if (session_id === null) return CARD.nobodyThere;
  if (set_aside || thread_status === "discarded") return CARD.letGo;
  if (session?.state !== "open") return CARD.closed;
  const names = session.agents.flatMap((id) => {
    const agent = agents.get(id);
    return agent && !agent.archived ? plainName(agent.name) : [];
  });
  if (!isAgain) return CARD.isTold(names);
  const given = builds.filter(({ start }) => start === "started").length;
  return given === 0 ? AGAIN.told : `${AGAIN.told} ${AGAIN.builds(given)}`;
}

function OwnAnswer({
  text,
  busy,
  onText,
  give,
  cancel,
}: {
  text: string;
  busy: boolean;
  onText: (text: string) => void;
  give: () => void;
  cancel: () => void;
}) {
  const field = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const [wasThere] = useState(text !== "");
  useEffect(() => {
    // Somebody has just asked for it. What was there before takes no keyboard.
    if (!wasThere) field.current?.focus();
  }, [wasThere]);
  const isReady = text.trim() !== "";
  return (
    <form
      className="decision-own"
      onSubmit={(event) => {
        event.preventDefault();
        if (isReady) give();
      }}
    >
      <TextField
        label={OWN.label}
        note={OWN.note}
        value={text}
        maxLength={DECISION_LIMITS.answer}
        inputRef={field}
        onText={onText}
        onKeyDown={(event) => {
          if (event.key !== "Escape") return;
          event.preventDefault();
          event.stopPropagation();
          cancel();
        }}
      />
      <div className="buttons">
        <Button weight="main" type="submit" busy={busy} disabled={!isReady}>
          {OWN.give}
        </Button>
        <Button weight="quiet" onClick={cancel}>
          {OWN.cancel}
        </Button>
      </div>
    </form>
  );
}

/** The inbox knows how long it can wait, so it is put off there. */
function Later({
  of: { id },
  busy,
  settle,
}: {
  of: Decision;
  busy: boolean;
  settle: (words?: string) => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const waiting = useAction("Not put off.");
  const item = useInbox()?.items.find(
    ({ detail }) => "decision" in detail && detail.decision.id === id,
  );
  if (!item || item.can_wait === null) return null;
  return (
    <>
      <LaterButton
        ref={button}
        item={item}
        wait={item.can_wait}
        busy={busy || waiting.busy}
        choose={(item, { until }) =>
          void waiting.run(async () => {
            const { isDone } = await putOff(item, until);
            if (!isDone) return settle(CHANGED.later);
            settle();
            toast({
              text: `${backAt(until, Date.now())}. ${UNDER_LATER}`,
              undo: async () => void (await takeBack(item)),
            });
          })
        }
      />
      {waiting.problem !== undefined && <Problem>{waiting.problem}</Problem>}
    </>
  );
}
