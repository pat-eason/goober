// What a session says about agents who answer with a plan of the user's: that they
// do, where the plan shows its own usage, and what such an agent can't do yet.
// Somebody with a key says nothing of this, because their replies have a price.

import type { Message } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { plainName } from "../identifiers/names.tsx";
import {
  CANT_READ,
  isUsedUpWords,
  USAGE_PAGES,
} from "../providers/place-words.ts";
import { cantRead } from "../reading/words.ts";
import { Button } from "../settings/parts/parts.tsx";
import { isPlan, PLANS, type PlanId, yourPlan } from "../settings/providers.ts";
import { Bar } from "./bar.tsx";
import type { Participant } from "./composer.tsx";
import type { Conversation } from "./data/conversation.ts";
import { useShown } from "./data/talk.ts";
import { type PlanUse, usePlanUse } from "./plan-use.ts";

const names = new Intl.ListFormat("en");
const nameOf = ({ agent }: Participant) => plainName(agent.name);

/** Beside who answers. Nothing for a session in which everybody has a key. */
export function UsingPlans({
  participants,
  conversation,
}: {
  participants: readonly Participant[];
  /** None before the first message. There is no usage to look at then. */
  conversation?: Conversation;
}) {
  return PLANS.map((plan) => {
    const on = participants.filter(({ agent }) => agent.provider === plan);
    if (on.length === 0) return null;
    const isAll = on.length === participants.length;
    const who = isAll ? "" : ` for ${names.format(on.map(nameOf))}`;
    return conversation ? (
      <InUse
        key={plan}
        plan={plan}
        who={who}
        on={on}
        conversation={conversation}
      />
    ) : (
      <NotYet key={plan} plan={plan} who={who} />
    );
  });
}

interface Used {
  plan: PlanId;
  /** Whom it is for, if not for everybody. */
  who: string;
}

function wordsOf(use: PlanUse, { plan, who }: Used): string {
  switch (use.by) {
    case "plan":
      return `Using ${yourPlan(plan)}${who}.`;
    case "credits":
      return `Using usage credits${who}.`;
    case "nobody":
      return isUsedUpWords(plan, use.until);
  }
}

function NotYet(used: Used) {
  const words = wordsOf(usePlanUse(used.plan), used);
  return (
    <>
      {" "}
      <span className="using-plan">{words}</span>
    </>
  );
}

function InUse({
  on,
  conversation,
  ...used
}: Used & { on: readonly Participant[]; conversation: Conversation }) {
  const { plan } = used;
  const { burst } = useShown(conversation);
  const isOn = (agent: string | null | undefined) =>
    on.some(({ id }) => id === agent);
  let last: Message | undefined;
  for (const message of conversation.messages())
    if (isOn(message.agent_id) && message.state !== "streaming") last = message;
  const question = burst?.question ?? undefined;
  const use = usePlanUse(plan, conversation.line.session, {
    question: isOn(question?.agent_id) ? question : undefined,
    last,
  });
  return (
    <>
      {" "}
      <span className="using-plan">
        {wordsOf(use, used)}{" "}
        <a
          href={USAGE_PAGES[plan]}
          title={USAGE_PAGES[plan]}
          aria-label={`Manage usage of ${yourPlan(plan)}`}
        >
          Manage usage
        </a>
      </span>
    </>
  );
}

/** Sessions in which the user has read it. It is no news after that. */
let read: ReadonlySet<string> = new Set();
const watchers = new Set<() => void>();
const watch = (changed: () => void): (() => void) => {
  watchers.add(changed);
  return () => watchers.delete(changed);
};
const wasRead = (session: string): void => {
  read = new Set([...read, session]);
  for (const watcher of [...watchers]) watcher();
};

/** Those who can't read files, as long as the user hasn't been told here. */
export function useCantRead(
  session: string,
  participants: readonly Participant[],
  /** Those whose model took nothing to read with. */
  refusing: ReadonlySet<string>,
): readonly Participant[] {
  const isKnown = useSyncExternalStore(watch, () => read.has(session));
  return isKnown
    ? []
    : participants.filter(
        ({ id, agent }) => isPlan(agent.provider) || refusing.has(id),
      );
}

export function CantReadNotice({
  session,
  who,
}: {
  session: string;
  who: readonly Participant[];
}) {
  const close = () => wasRead(session);
  const onPlans = who.filter(({ agent }) => isPlan(agent.provider));
  const refusing = who.filter((each) => !onPlans.includes(each));
  return (
    <Bar kind="cant-read" close={close}>
      <p>
        {[
          onPlans.length > 0 && CANT_READ(names.format(onPlans.map(nameOf))),
          ...refusing.map((each) => cantRead(nameOf(each))),
        ]
          .filter(Boolean)
          .join(" ")}
      </p>
      <div className="buttons">
        <Button weight="quiet" onClick={close}>
          Got it
        </Button>
      </div>
    </Bar>
  );
}
