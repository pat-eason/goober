// "Ask Margo to write this", from the whole conversation: what it can cost and who pays
// for it, what comes of a click on that, and the way back to the text that was there.
// It is in one row with the other ways to a text. How far it is, is in data/draft.ts.

import type {
  HandoffDraftOffer,
  PlanDocumentMarks,
  Project,
  Session,
} from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { GoesThereToo, newProviders, Out } from "../chat/bars.tsx";
import type { Participant } from "../chat/composer.tsx";
import { participantsOf } from "../chat/conversation.tsx";
import { Amount } from "../chat/cost.tsx";
import { useConversation, useShown } from "../chat/data/talk.ts";
import { usePlanWay } from "../chat/plan-questions.ts";
import { nameOfTime, Skeleton } from "../chat/thinking.tsx";
import { Avatar } from "../identifiers/marks.tsx";
import { plainName, written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { useFacts } from "../providers/place-facts.ts";
import { isWayTo } from "../providers/places.ts";
import { WHY_THAT_MATTERS } from "../reading/words.ts";
import { Button } from "../settings/parts/parts.tsx";
import { isPlan, yourPlan } from "../settings/providers.ts";
import { DownIcon } from "../shell/icons.tsx";
import { focusIn } from "../tasks/focus.ts";
import { MenuButton } from "../tasks/row.tsx";
import { usePlace } from "../tasks/text.tsx";
import { type Anchor, Menu } from "../workarea/menu.tsx";
import { markWords } from "../workarea/plan/documents/words.ts";
import type { Brief, From, Kept } from "./data/briefs.ts";
import {
  type End,
  isInPlace,
  type Other,
  type WrittenFrom,
} from "./data/draft.ts";
import { draftOf, useDraftState } from "./data/drafts.ts";
import { briefs } from "./data/handoffs.ts";
import { codeOf, wayFrom, whyWithout } from "./draft-ends.ts";
import { costOf, DRAFT, FROM, takenOff } from "./words.ts";
import "./draft.css";

/**
 * What was pressed is gone then. The keyboard goes on at the heading of the text, and
 * never to a button that costs something.
 */
export const stayAt = (pressed: Element): void =>
  focusIn(pressed.closest(".handoff-what"), "h3[tabindex], textarea");

/** The other half of a double click was meant for what was here before the first. */
const isSecond = (detail: number): boolean => detail > 1;

// Where the text is from --------------------------------------------------------------

/** In the place of "This is what Margo said". */
export function CameFromDraft({
  session,
  from,
  draft,
  isChanged,
  hasTasks,
}: {
  session: string;
  from: From;
  draft: WrittenFrom;
  isChanged: boolean;
  /** Some go along with the text. */
  hasTasks: boolean;
}) {
  const name = useNameOf(from.agent);
  const place = usePlace(session, from.thread ?? null);
  const { messages, left_out, taken_off, cost } = draft;
  const thread = from.thread === undefined ? undefined : place;
  return (
    <div className="handoff-from handoff-notes">
      <p>
        {DRAFT.wrote(name, messages, thread)} {costOf(cost)}
        {isChanged && ` ${FROM.isChanged}`}
      </p>
      <Mark of={draft} />
      {left_out > 0 && <p>{DRAFT.leftOut(left_out)}</p>}
      {taken_off !== null && <p>{takenOff(taken_off, name, hasTasks)}</p>}
    </div>
  );
}

/**
 * What whoever wrote it had read before. It stays with the text until that is sent,
 * also after the user has changed it.
 */
export function Mark({ of: { marks } }: { of: { marks: PlanDocumentMarks } }) {
  const words = markWords(marks);
  if (words === undefined) return null;
  const isRead = marks.read_files || marks.read_web;
  return (
    <p data-mark="">
      {words}.{isRead && ` ${WHY_THAT_MATTERS}`}
    </p>
  );
}

function useNameOf(agent: string | undefined): string {
  return plainName(useAll("agents").get(agent ?? "")?.name, "An agent");
}

// The page's part ---------------------------------------------------------------------

/** The other ways to a text, in the same row. */
export interface Beside {
  first?: ReactNode;
  last?: ReactNode;
}

export interface DraftPart {
  /** Below where the text is from. */
  row: ReactNode;
  /** In the place of the text, for as long as it is being written. */
  instead?: ReactNode;
  /** Why there is no Start then. */
  waits?: string;
}

export function useDraft(
  session: Session,
  project: Project,
  kept: Kept,
  {
    isFixed,
    isBackground,
    beside,
  }: {
    /** Nothing on the page can be changed any more. */
    isFixed: boolean;
    /** There are tasks, and this is what goes along with them. */
    isBackground: boolean;
    beside: Beside;
  },
): DraftPart {
  const { id } = session;
  const agents = useAll("agents");
  const { all } = useMemo(
    () => participantsOf(session, agents),
    [session, agents],
  );
  const { asked } = kept.draft ?? {};
  const thread = asked ? asked.thread : kept.brief?.from?.thread;
  const line = JSON.stringify([id, thread, all.map(({ id }) => id)]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `line` is all of it.
  useEffect(() => {
    if (!isFixed) draftOf(id).want({ thread, agents: all.map(({ id }) => id) });
  }, [line, isFixed]);
  // Until the next one is asked for.
  const [peeksAt, setPeeksAt] = useState<string>();
  const { running } = useDraftState(id);
  const name = useNameOf(asked?.offer.agent_id ?? running?.agent_id);
  if (isFixed) return { row: undefined };

  const isThread = thread !== undefined;
  /** A plan document goes along, and what an agent writes meanwhile doesn't. */
  const isAside = kept.document !== undefined;
  if (asked) {
    const { offer, at } = asked;
    const isFor = !isAside && isInPlace(kept);
    const isPeeking = peeksAt === asked.id || !isFor;
    const peek = isFor && kept.brief !== undefined && (
      <button
        type="button"
        className="plan-link"
        onClick={() => setPeeksAt(isPeeking ? undefined : asked.id)}
      >
        {isPeeking ? DRAFT.hideMine : DRAFT.showMine}
      </button>
    );
    const row = (
      <Going
        session={id}
        words={DRAFT.isWriting(name, isThread)}
        since={at}
        offer={offer}
        peek={peek}
      />
    );
    if (isPeeking) return { row };
    return { row, instead: <Place />, waits: DRAFT.waits(name) };
  }
  if (running)
    return {
      row: <Going session={id} words={DRAFT.elsewhere(name, isThread)} />,
    };
  if (isAside) return { row: undefined };
  return {
    row: (
      <Still
        // Another conversation has another price.
        key={line}
        session={session}
        project={project}
        kept={kept}
        all={all}
        thread={thread}
        isBackground={isBackground}
        beside={beside}
      />
    ),
  };
}

export const Place = () => (
  <div className="handoff-text">
    <Skeleton />
  </div>
);

// While it is written -------------------------------------------------------------------

function Going({
  session,
  words,
  since,
  offer,
  peek,
}: {
  session: string;
  words: string;
  /** Undefined for one that somebody else has asked for. */
  since?: number;
  offer?: HandoffDraftOffer;
  peek?: ReactNode;
}) {
  const { isStopping } = useDraftState(session);
  return (
    <div className="handoff-draft" data-draft="going">
      <div className="handoff-draft-words">
        <p>
          <span role="status">{words}</span>
          {since !== undefined && <Since since={since} />}
        </p>
        <p className="handoff-from">
          {offer && (
            <>
              <WhoPays offer={offer} isSentence /> {DRAFT.goOn}{" "}
            </>
          )}
          {peek}
        </p>
      </div>
      <Button
        busy={isStopping}
        onClick={({ currentTarget }) => {
          draftOf(session).stop();
          stayAt(currentTarget);
        }}
      >
        {isStopping ? DRAFT.stopping : DRAFT.stop}
      </Button>
    </div>
  );
}

/** Not for a screen reader, which would say each second. */
function Since({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const seconds = Math.max(0, Math.floor((now - since) / 1000));
  return (
    <span className="thinking-time" aria-hidden="true">
      , {nameOfTime(seconds)}
    </span>
  );
}

// Before and after -----------------------------------------------------------------------

/** What it can cost, and who pays. As a sentence, or beside the button. */
function WhoPays({
  offer: { micro_usd: micro, on_plan, provider, credits },
  isSentence = false,
}: {
  offer: HandoffDraftOffer;
  isSentence?: boolean;
}) {
  let words: ReactNode;
  if (credits !== "no") words = DRAFT.onCredits;
  else if (on_plan)
    words = DRAFT.onPlan(isPlan(provider) ? yourPlan(provider) : "your plan");
  else if (micro === null) words = DRAFT.unknown;
  else if (micro === 0) words = DRAFT.free;
  else
    words = (
      <>
        {DRAFT.upTo} <Amount micro={micro} isMost />
      </>
    );
  return (
    <span className={isSentence ? "handoff-sentence" : undefined}>
      {words}
      {isSentence && "."}
    </span>
  );
}

/** Nobody is writing: what came of the last time, and what the next one costs. */
function Still({
  session,
  project,
  kept,
  all,
  thread,
  isBackground,
  beside: { first: before, last: after },
}: {
  session: Session;
  project: Project;
  kept: Kept;
  all: readonly Participant[];
  thread: string | undefined;
  isBackground: boolean;
  beside: Beside;
}) {
  const { id } = session;
  const { others = [], isLate, end, writer } = kept.draft ?? {};
  const draft = draftOf(id);
  const { offers } = useDraftState(id);
  const facts = useFacts({ look: false });
  const conversation = useConversation(
    useMemo(() => ({ session: id, thread }), [id, thread]),
  );
  const { phase } = useShown(conversation);
  const first = useRef<string>(undefined);

  const able = (offers ?? []).filter(({ provider }) =>
    isWayTo(facts, provider),
  );
  const by = (agent: string | undefined) =>
    able.find(({ agent_id }) => agent_id === agent);
  // Who is there stays there. Otherwise it would be somebody else under the pointer
  // when another agent has said something.
  const offer =
    by(writer) ??
    by(first.current) ??
    able.find(({ credits }) => credits !== "asks") ??
    able[0];
  first.current = offer?.agent_id;
  const isKnown = phase === "ready" && offer !== undefined;
  const { brief } = kept;
  const now = brief?.from?.draft;
  const isOwn = now !== undefined && end === undefined;
  const late = isLate ? others[0] : undefined;
  const rest = isLate ? others.slice(1) : others;
  const use = (other: Other) => (pressed: Element) => {
    draft.use(other);
    stayAt(pressed);
  };
  if (!isKnown && !end && others.length === 0 && !before && !after) return null;
  return (
    <>
      {late?.brief?.from && (
        <Late
          agent={late.brief.from.agent}
          use={use(late)}
          keep={() =>
            briefs.change(id, { draft: { ...kept.draft, isLate: undefined } })
          }
        />
      )}
      {end && <Ended session={id} thread={thread} end={end} />}
      <div className="handoff-draft" data-draft="offer">
        {before}
        {rest.map((other, at) => (
          <Button
            // biome-ignore lint/suspicious/noArrayIndexKey: they stay in their order.
            key={at}
            weight="quiet"
            onClick={({ detail, currentTarget }) => {
              if (isSecond(detail)) return;
              use(other)(currentTarget);
            }}
          >
            <NameOf other={other} />
          </Button>
        ))}
        {isKnown && (
          <Offered
            words={(name) =>
              end
                ? DRAFT.retry(name)
                : isOwn
                  ? DRAFT.again(name)
                  : DRAFT.write(name, isBackground)
            }
            offer={offer}
            able={able}
            all={all}
            answered={
              new Set(
                [...conversation.messages()].map(({ agent_id }) => agent_id),
              )
            }
            project={project.id}
            session={id}
            thread={thread}
            hasMore={isOwn && offer.messages > now.messages}
          />
        )}
        {after}
      </div>
    </>
  );
}

function Offered({
  words,
  offer,
  able,
  all,
  answered,
  project,
  session,
  thread,
  hasMore,
}: {
  /** What the button says for whoever is asked. */
  words: (name: string) => string;
  offer: HandoffDraftOffer;
  able: readonly HandoffDraftOffer[];
  all: readonly Participant[];
  /** Everybody who has said something here. */
  answered: ReadonlySet<string | null>;
  project: string;
  session: string;
  thread: string | undefined;
  /** More was said since the text on the page was written. */
  hasMore: boolean;
}) {
  const id = useId();
  const [menu, setMenu] = useState<Anchor>();
  const row = useRef<HTMLSpanElement>(null);
  const draft = draftOf(session);
  const names = (agents: readonly Participant[]) =>
    agents.map(({ agent }) => plainName(agent.name));
  const who = all.find((each) => each.id === offer.agent_id);
  if (who === undefined) return null;
  const known = all.filter(({ id }) => answered.has(id));
  const can = all.filter((each) =>
    able.some(({ agent_id }) => agent_id === each.id),
  );
  const others = can.filter((each) => each !== who);
  const cannot = all.filter((each) => !can.includes(each));
  const why = cannot.length > 0 ? DRAFT.cannot(names(cannot)) : undefined;
  const strangers = newProviders(can, known);
  const newOnes = others.filter((each) => strangers.includes(each));
  const [name = ""] = names([who]);
  const asksFirst = offer.credits === "asks";
  const ask = (its: HandoffDraftOffer) => {
    draft.choose(its.agent_id);
    // Nobody can say yes to usage credits here. What to do instead comes then.
    if (its.credits !== "asks") void draft.write(its);
  };
  return (
    <>
      {asksFirst && <AsksFirst name={name} session={session} thread={thread} />}
      <span className="handoff-from handoff-who" ref={row}>
        {!asksFirst && (
          <Button
            title={DRAFT.from(thread !== undefined)}
            aria-describedby={id}
            onClick={({ detail, currentTarget }) => {
              if (isSecond(detail)) return;
              void draft.write(offer);
              stayAt(currentTarget);
            }}
          >
            {words(name)}
          </Button>
        )}
        {others.length > 0 && (
          <MenuButton
            aria-label={DRAFT.others}
            title={DRAFT.others}
            isShown={menu !== undefined}
            show={setMenu}
          >
            <DownIcon />
          </MenuButton>
        )}
        {!asksFirst && (
          <span id={id}>
            <span className="unseen">{DRAFT.from(thread !== undefined)}, </span>
            <WhoPays offer={offer} />
          </span>
        )}
      </span>
      {!asksFirst && (hasMore || strangers.includes(who)) && (
        <p className="note">
          {hasMore && DRAFT.moreWasSaid}{" "}
          {strangers.includes(who) && (
            <GoesThereToo who={[who]} project={project} />
          )}
        </p>
      )}
      {others.length === 0 && why !== undefined && (
        <p className="note">{why}</p>
      )}
      {menu && (
        <Menu
          at={menu}
          label={DRAFT.others}
          groups={[
            {
              items: others.flatMap((each) => {
                const its = able.find(({ agent_id }) => agent_id === each.id);
                if (its === undefined) return [];
                return {
                  id: each.id,
                  name: words(plainName(each.agent.name)),
                  icon: (
                    <Avatar
                      name={written(each.agent.name)}
                      place={each.place}
                    />
                  ),
                  aside: <WhoPays offer={its} />,
                  run: () => {
                    if (row.current) stayAt(row.current);
                    ask(its);
                  },
                };
              }),
            },
          ]}
          note={
            newOnes.length > 0 || why !== undefined ? (
              <>
                {newOnes.length > 0 && (
                  <GoesThereToo who={newOnes} project={project} inMenu />
                )}{" "}
                {why}
              </>
            ) : undefined
          }
          close={() => setMenu(undefined)}
        />
      )}
    </>
  );
}

/** Nobody can say yes to usage credits here, only in a conversation. */
const AsksFirst = ({
  name,
  session,
  thread,
}: {
  name: string;
  session: string;
  thread: string | undefined;
}) => (
  <p className="note">
    {DRAFT.asksFirst(name, thread !== undefined)}{" "}
    <a className="plan-link" href={placeOf.thread(session, thread)}>
      {DRAFT.toConversation}
    </a>
  </p>
);

/** What isn't on the page, by whose it is. */
function NameOf({ other: { brief } }: { other: Other }): string {
  const name = useNameOf(brief?.from?.agent);
  if (brief === undefined) return DRAFT.takeNone;
  const { from, isChanged } = brief;
  if (from?.draft) return DRAFT.takeTheirs(name);
  return from?.message !== undefined && !isChanged
    ? DRAFT.takeMessage
    : DRAFT.takeMine;
}

/** It came while the user was at something else, so it waits here. */
function Late({
  agent,
  use,
  keep,
}: {
  agent: string | undefined;
  use: (pressed: Element) => void;
  keep: () => void;
}) {
  const name = useNameOf(agent);
  return (
    <div className="handoff-offered">
      <p role="status">{DRAFT.isLate(name)}</p>
      <Button onClick={({ currentTarget }) => use(currentTarget)}>
        {DRAFT.takeTheirs(name)}
      </Button>
      <Button
        weight="quiet"
        onClick={({ currentTarget }) => {
          keep();
          stayAt(currentTarget);
        }}
      >
        {DRAFT.keep}
      </Button>
    </div>
  );
}

// An end without a text ------------------------------------------------------------------

function Ended({
  session,
  thread,
  end,
}: {
  session: string;
  thread: string | undefined;
  end: End;
}) {
  const agent = useAll("agents").get(end.agent);
  const name = plainName(agent?.name, "An agent");
  const code = codeOf(end);
  const planWay = usePlanWay(
    code,
    agent && { id: agent.id, name, provider: agent.provider },
  );
  const way = planWay ?? wayFrom(end, code, agent?.provider, session, thread);
  return (
    <div className="handoff-ended" data-end={end.is}>
      <p role="status">{whyWithout(end, name)}</p>
      {way && <Out way={way} weight="quiet" />}
    </div>
  );
}

/** For whoever comes from another message to a text that is an agent's. */
export function useOfferedWords(brief: Brief | undefined): string {
  const name = useNameOf(brief?.from?.agent);
  return brief?.from?.draft && !brief.isChanged
    ? FROM.offeredOver(name)
    : FROM.offered;
}
