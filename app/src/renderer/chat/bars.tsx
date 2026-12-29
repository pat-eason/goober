// Lines above the field: who is writing, what the engine wants to know before it
// spends more, what waits, and what is good to know before sending.

import type { Burst, Message, Question } from "@goober/protocol";
import { type MouseEvent, useEffect, useState } from "react";
import { shareOf, type Use } from "../context-meter/words.ts";
import { plainName } from "../identifiers/names.tsx";
import { useHasKey } from "../nav/data/keys.ts";
import { explainCode, hasCode, Refusal } from "../nav/data/problems.ts";
import { here, placeOf } from "../nav/places.ts";
import { nameWithPlace, usePlace } from "../providers/data.ts";
import { AlsoReads, GoesToPlan } from "../providers/goes-to-plan.tsx";
import { MakerLink } from "../providers/maker-link.tsx";
import { InsteadNotice, KeyOrPlan } from "../providers/plan-instead.tsx";
import { roundDollars, showDollars, spentDollars } from "../settings/money.ts";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
  type Weight,
} from "../settings/parts/parts.tsx";
import { isPlan, LITELLM, providerName } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { WaitingDot } from "../shell/icons.tsx";
import { addressOf } from "../shell/routes.ts";
import { counted } from "../workspaces/words.ts";
import { Bar } from "./bar.tsx";
import type { Participant } from "./composer.tsx";
import type { Conversation, Line } from "./data/conversation.ts";
import {
  type Asked,
  askAboutPlan,
  isAboutPlan,
  useSince,
  type WayOut,
} from "./plan-questions.ts";

const names = new Intl.ListFormat("en");
const nameOf = ({ agent }: Participant) => plainName(agent.name);

const IN_LINE =
  "Goober writes only a few replies at once on a plan, so that they don't get in each other's way.";

/** Ends the burst. It shows at once, and the engine answers when it is so. */
export async function stop(
  conversation: Conversation,
  burst: Burst,
): Promise<void> {
  conversation.putBurst(await call("burst.stop", { id: burst.id }));
}

/**
 * Who is writing, who comes after, and the way to stop them. On a plan only a few
 * replies are written at once, and somebody can have to wait for that. It ends by
 * itself, so it asks for nothing.
 *
 * Beside the button of the field it is as small as it can be: the conversation says
 * already who is writing, so here only a screen reader hears that again.
 */
export function Writing({
  conversation,
  burst,
  now,
  hasBegun,
  isReading = false,
  next,
  waits,
  isInRow = false,
}: {
  conversation: Conversation;
  burst: Burst;
  now: Participant | undefined;
  /** There is a word of it. Until then the agent thinks. */
  hasBegun: boolean;
  /** It has looked at something in the project by now. */
  isReading?: boolean;
  next: readonly Participant[];
  /** Whose turn it is, and there is no room for one more reply on the plan. */
  waits: Participant | undefined;
  /** Beside the button of the field. */
  isInRow?: boolean;
}) {
  const { busy, problem, run } = useAction("Not stopped.");
  const [first, ...rest] = next;
  const after = waits
    ? next.filter((each) => each !== waits)
    : now
      ? next
      : rest;
  const who = waits
    ? `${nameOf(waits)} waits for another reply to finish.`
    : now
      ? `${nameOf(now)} is ${hasBegun ? "writing" : isReading ? "reading files" : "thinking"}.`
      : first
        ? `${nameOf(first)} is thinking.`
        : "Goober is finishing this.";
  return (
    <Bar kind={waits ? "in-line" : "writing"} isInRow={isInRow}>
      <p title={waits && IN_LINE}>
        {!waits && !isInRow && (
          <span className="bar-track" aria-hidden="true" />
        )}
        <span>
          <span className={isInRow ? "unseen" : undefined}>
            {busy ? "Stopping." : who}
          </span>{" "}
          {!busy && after.length > 0 && (
            <span className="soft">
              {names.format(after.map(nameOf))}{" "}
              {after.length === 1 ? "is" : "are"} next.
            </span>
          )}
        </span>
      </p>
      <div className="buttons">
        <Button
          busy={busy}
          data-slash="stop"
          title="Stop. Command and full stop does the same."
          onClick={() => void run(() => stop(conversation, burst))}
        >
          Stop
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Bar>
  );
}

const money = (micro: number | null, show = spentDollars) =>
  micro === null ? "an unknown amount" : show(micro);

/** All the digits of what is rounded in the question. Undefined without any. */
export function exactly(question: Question): string | undefined {
  const { reserve_micro_usd: reserve, spent_micro_usd: spent } = question;
  const all = [
    reserve !== null && `${showDollars(reserve)} at most for this reply`,
    spent !== null && `${showDollars(spent)} so far`,
  ].filter((each) => each !== false);
  return all.length > 0 ? `Exactly ${names.format(all)}.` : undefined;
}

const LITELLM_LINK = { href: placeOf.litellm, label: "Open LiteLLM" };

/** The inbox asks the same, in the same words. */
export function useWordsFor(
  question: Question,
  who: Participant | undefined,
): Asked;
export function useWordsFor(
  question: Question | undefined,
  who: Participant | undefined,
): Asked | undefined;
export function useWordsFor(
  question: Question | undefined,
  who: Participant | undefined,
): Asked | undefined {
  const hasKey = useHasKey(
    question?.code === "no_key" ? who?.agent.provider : undefined,
  );
  const since = useSince(question, who?.agent.provider);
  if (question === undefined) return undefined;
  const held = who && {
    id: who.id,
    name: nameOf(who),
    provider: who.agent.provider,
  };
  return isAboutPlan(question)
    ? askAboutPlan(question, held, since)
    : wordsFor(question, who, hasKey);
}

/** `hasKey` is whether the agent has got a key since it was held back. */
function wordsFor(
  question: Question,
  who: Participant | undefined,
  hasKey: boolean,
): Asked {
  const name = who ? nameOf(who) : "An agent";
  const { code, reason, reply } = question;
  const [reserve, spent, limit] = [
    money(question.reserve_micro_usd, roundDollars),
    money(question.spent_micro_usd),
    // The user has chosen it, so it is as it was typed.
    question.limit_micro_usd === null
      ? "your limit"
      : showDollars(question.limit_micro_usd),
  ];
  const limits = {
    href: addressOf("settings", "limits"),
    label: "Open limits",
  };
  switch (code) {
    case "ask_to_continue": {
      if (reply && (reply.files > 0 || reply.message_id !== null)) {
        const most = reply.answer_micro_usd;
        const files =
          reply.files > 0
            ? `has read ${counted(reply.files, "file", "files")}`
            : "has looked things up";
        return {
          title: `Let ${name} go on for up to ${reserve} more?`,
          text: `It ${files} for ${money(reply.spent_micro_usd)} so far. ${
            reason === "overrun"
              ? "One request cost more than expected."
              : reason === "unpriced"
                ? "Goober doesn't know what all of that has cost."
                : `You want to be asked before a message passes ${limit}.`
          }`,
          yes: "Go on",
          ...(most !== null && {
            now: `Answer with what it has, up to ${roundDollars(most)}`,
          }),
        };
      }
      const why =
        reason === "overrun"
          ? `The reply before this cost more than expected, and this has come to ${spent} so far.`
          : reason === "unpriced"
            ? `Goober doesn't know what an earlier reply has cost. What it knows of is ${spent}.`
            : `Your message has cost ${spent} so far, and you want to be asked before it passes ${limit}.`;
      return {
        title: `Continue? The reply from ${name} costs ${reserve} at most.`,
        text: why,
        yes: "Continue",
      };
    }
    case "daily_stop":
      return {
        title: `Your limit for today stops ${name} here.`,
        text: `Today has cost ${spent} of ${limit}, and this reply can cost up to ${reserve}. Nothing is sent until you raise the limit or the next day begins.`,
        yes: "Try again",
        link: limits,
      };
    case "limits_not_set":
    case "plan_limits_not_set":
      return {
        title: `${name} can't answer without your limits.`,
        text: explainCode(code),
        yes: "Try again",
        link: { href: placeOf.firstLimits(here()), label: "Choose limits" },
      };
    case "price_unknown":
      return {
        title: `Goober doesn't know what ${name} costs.`,
        text:
          who?.agent.provider === LITELLM
            ? "So it can't keep to your limits. Enter what you pay for the model, or turn both limits off."
            : "So it can't keep to your limits. Enter the price from the provider's website, or turn both limits off.",
        yes: "Try again",
        link:
          who?.agent.provider === LITELLM
            ? { href: placeOf.litellm, label: "Enter the price" }
            : who
              ? {
                  href: placeOf.agent(who.id, here()),
                  label: "Enter the price",
                }
              : limits,
      };
    case "no_address":
      return {
        title: `${name} has nowhere to ask.`,
        text: "Its model comes from LiteLLM, and there is no address for that. Enter one, and try again.",
        yes: "Try again",
        link: LITELLM_LINK,
      };
    case "model_not_chosen":
      return {
        title: `${name} can't use its model.`,
        text: "It isn't one of the models you use from LiteLLM. Choose it there, or give this agent another one.",
        yes: "Try again",
        link: LITELLM_LINK,
      };
    case "no_key":
      if (who && isPlan(who.agent.provider))
        return {
          title: `${name} answers with ${providerName(who.agent.provider)} now.`,
          text: "It needs no key for that. Try again, and the answer comes.",
          yes: "Try again",
        };
      if (hasKey && who)
        return {
          title: `${name} has a key now.`,
          text: `The key for ${providerName(who.agent.provider)} is set. Try again, and ${name} answers.`,
          yes: "Try again",
        };
      if (who?.agent.provider === LITELLM)
        return {
          title: `${name} has no key to answer with.`,
          text: "There is none for the address of your LiteLLM. Enter it, or say that it needs none, and try again.",
          yes: "Try again",
          link: LITELLM_LINK,
        };
      return {
        title: `${name} has no key to answer with.`,
        text: `Add a key for ${who ? providerName(who.agent.provider) : "its provider"}, and try again.`,
        yes: "Try again",
        link: {
          href: placeOf.addKey(who?.agent.provider, here()),
          label: "Add a key",
        },
      };
    default:
      return {
        title: `${name} can't be asked right now.`,
        text: explainCode(code),
        yes: "Try again",
      };
  }
}

export const Out = ({ way, weight }: { way: WayOut; weight: Weight }) =>
  "maker" in way ? (
    <MakerLink way={way.maker} weight={weight} />
  ) : (
    <ButtonLink weight={weight} href={way.href}>
      {way.label}
    </ButtonLink>
  );

/**
 * The engine holds a request back until somebody answers. A yes names the
 * question and is good for the amount in it, so the engine takes one answer.
 * Here it has to be one click on this question: the second half of a double
 * click does not say yes to the next one, which can be there by then.
 *
 * Give it the `id` of the question as its key.
 */
export function Asking({
  conversation,
  burst,
  question,
  who,
}: {
  conversation: Conversation;
  burst: Burst;
  question: Question;
  who: Participant | undefined;
}) {
  const { title, text, yes, link, other, now } = useWordsFor(question, who);
  const exact = exactly(question);
  const { busy, problem, run } = useAction();
  useEffect(() => announce(`${title} ${text}`), [title, text]);
  const answer = async (way: "burst.continue" | "burst.answer_now") => {
    try {
      const shown = { id: burst.id, question: question.id };
      conversation.putBurst(
        await (way === "burst.continue"
          ? call("burst.continue", shown)
          : call("burst.answer_now", shown)),
      );
    } catch (error) {
      if (!hasCode(error, "question_answered")) throw error;
      // It is on its way out of the screen. Nothing was sent because of this.
      throw new Refusal("Somebody has answered this already.");
    }
  };
  const once = (job: () => Promise<unknown>) => (event: MouseEvent) => {
    if (event.detail <= 1) void run(job);
  };
  return (
    <Bar kind="question" data-code={question.code}>
      <div className="bar-text" title={exact}>
        <p className="bar-title">
          <WaitingDot />
          <span>{title}</span>
        </p>
        <p className="soft">{text}</p>
        {exact !== undefined && <p className="soft exact">{exact}</p>}
        {question.code === "no_key" && who && (
          <InsteadNotice agent={who.agent} />
        )}
      </div>
      <div className="buttons">
        {/* What has to come first is the main thing to do. */}
        {link &&
          (question.code === "no_key" && who && "href" in link ? (
            <KeyOrPlan agent={who.agent} {...link} />
          ) : (
            <Out way={link} weight="main" />
          ))}
        <Button
          weight={link ? "second" : "main"}
          busy={busy}
          onClick={once(() => answer("burst.continue"))}
        >
          {yes}
        </Button>
        {now !== undefined && (
          <Button busy={busy} onClick={once(() => answer("burst.answer_now"))}>
            {now}
          </Button>
        )}
        {other && <Out way={other} weight="second" />}
        <Button busy={busy} onClick={once(() => stop(conversation, burst))}>
          Stop
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Bar>
  );
}

/** Between two bursts there is a moment in which nothing is going on. */
const A_MOMENT = 1_500;

/**
 * Messages that nobody works on: the engine ended before their turn, or their
 * thread was parked. Neither sends anything by itself when it goes on.
 */
export function LeftWaiting({
  line: { session, thread },
  waiting,
}: {
  line: Line;
  waiting: readonly Message[];
}) {
  const [sure, setSure] = useState(false);
  const { busy, problem, run } = useAction("Not sent.");
  useEffect(() => {
    const timer = setTimeout(() => setSure(true), A_MOMENT);
    return () => clearTimeout(timer);
  }, []);
  if (!sure) return null;
  const { length } = waiting;
  return (
    <Bar kind="left-waiting">
      <p>
        <WaitingDot />
        <span>
          {length === 1 ? "A message is" : `${length} messages are`} still
          waiting, because Goober's engine ended before{" "}
          {length === 1 ? "its" : "their"} turn
          {thread === undefined
            ? "."
            : ", or the thread was parked. Sending them also sends what is left waiting elsewhere in this session."}
        </span>
      </p>
      <div className="buttons">
        <Button
          weight="main"
          busy={busy}
          onClick={() =>
            void run(() => call("session.send_waiting", { id: session }))
          }
        >
          Send now
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Bar>
  );
}

/** Time for a new session, as the engine says. The meter has the same number. */
export function NearlyFull({
  use,
  name,
  project,
}: {
  use: Use;
  name: string;
  project: string;
}) {
  const share = shareOf(use);
  return (
    <Bar kind="nearly-full">
      <p>
        This conversation takes up {share === undefined ? "most" : `${share}%`}{" "}
        of what {name} can read. A new session answers better and reads less.
      </p>
      <div className="buttons">
        <ButtonLink href={placeOf.newSession(project)}>New session</ButtonLink>
      </div>
    </Bar>
  );
}

/**
 * Who is asked for the first time here, while others have answered, and has
 * another provider than they. It gets everything that was said so far.
 */
export function newProviders(
  due: readonly Participant[],
  answered: readonly Participant[],
): Participant[] {
  if (answered.length === 0) return [];
  const known = new Set(answered.map(({ agent }) => agent.provider));
  return due.filter(
    (each) => !answered.includes(each) && !known.has(each.agent.provider),
  );
}

/** Somebody is mentioned who isn't asked, because they are not in the session. */
export function OutsideNotice({
  who,
  project,
  due,
  add,
  hasRoom,
  hasBegun,
}: {
  /** The one that the session is in. */
  project: string;
  who: readonly Participant[];
  /** Who answers instead. */
  due: readonly Participant[];
  add: (one: Participant) => Promise<void>;
  /** For one more agent in the session. */
  hasRoom: boolean;
  /** Something was said here, and whoever joins reads it. */
  hasBegun: boolean;
}) {
  const { busy, problem, run } = useAction("Nobody was added.");
  return (
    <Bar kind="outside">
      <p role="status">
        {names.format(who.map(nameOf))} {who.length === 1 ? "is" : "are"} not in
        this session
        {due.length === 0
          ? "."
          : `, so this goes to ${names.format(due.map(nameOf))}.`}
        {!hasRoom && " No more agents fit in here."}
      </p>
      {hasRoom &&
        byProvider(who).map((theirs) => (
          <GoesToPlan
            key={theirs.provider}
            who={theirs}
            where={{ project }}
            wasSaid={hasBegun}
            before={`Once added, ${names.format(theirs.names)} ${theirs.names.length === 1 ? "reads" : "read"} everything said here so far.`}
          />
        ))}
      {hasRoom && (
        <div className="buttons">
          {who.map((each) => (
            <Button
              key={each.id}
              busy={busy}
              onClick={() => void run(() => add(each))}
            >
              Add {nameOf(each)}
            </Button>
          ))}
        </div>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Bar>
  );
}

export function ProviderNotice(props: {
  who: readonly Participant[];
  project: string;
}) {
  return (
    <Bar kind="provider">
      <p>
        <span>
          <GoesThereToo {...props} />
        </span>
      </p>
    </Bar>
  );
}

/** Wherever they are asked, it is said before. `who` is from `newProviders`. */
export function GoesThereToo({
  who,
  project,
  inMenu,
}: {
  who: readonly Participant[];
  /** The one that the session is in. */
  project: string;
  inMenu?: boolean;
}) {
  const all = byProvider(who);
  const place = usePlace();
  const places = all.map(({ provider }) => nameWithPlace(provider, place));
  return (
    <>
      {names.format(who.map(nameOf))} {who.length === 1 ? "answers" : "answer"}{" "}
      through {names.format(places)}. Everything said here so far goes there too
      {all.some(({ provider }) => provider === LITELLM)
        ? ", and from LiteLLM to whichever company it asks."
        : "."}
      {all.map((theirs) => (
        <AlsoReads
          key={theirs.provider}
          who={theirs}
          where={{ nowIn: project }}
          inMenu={inMenu ?? false}
        />
      ))}
    </>
  );
}

/** Those with the same provider together. */
const byProvider = (who: readonly Participant[]) =>
  [...new Set(who.map(({ agent }) => agent.provider))].map((provider) => {
    const theirs = who.filter(({ agent }) => agent.provider === provider);
    return {
      provider,
      names: theirs.map(nameOf),
      ids: theirs.map(({ id }) => id),
    };
  });
