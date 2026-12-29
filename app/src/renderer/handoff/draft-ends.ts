// Why an agent has written no text: a sentence or two for the person who wanted one,
// and one way on from there. Another try is beside it anyway.

import type { WhyUnfinished } from "@goober/protocol";
import type { WayOut } from "../chat/plan-questions.ts";
import { explainCode, explainCodeAside } from "../nav/data/problems.ts";
import { here, placeOf } from "../nav/places.ts";
import { LITELLM } from "../settings/providers.ts";
import { addressOf } from "../shell/routes.ts";
import type { End } from "./data/draft.ts";
import { costOf, DRAFT } from "./words.ts";

/** What the provider or the engine calls it. */
export const codeOf = (end: End): string | undefined =>
  end.is === "refused"
    ? end.code
    : end.is === "unfinished"
      ? (end.problem ?? undefined)
      : undefined;

export function whyWithout(end: End, name: string): string {
  switch (end.is) {
    // Nothing was sent, so there is no cost to talk about.
    case "refused":
      return explainCodeAside(end.code, name, "write it yourself");
    case "closed":
      return `${DRAFT.closed(name)} ${DRAFT.isCounted}`;
    case "lost":
      return `${DRAFT.lost(name)} ${DRAFT.isCounted}`;
    case "unfinished":
      return [
        UNFINISHED[end.why](name),
        end.why === "failed" &&
          end.problem !== null &&
          explainCode(end.problem),
        costOf(end.cost),
      ]
        .filter(Boolean)
        .join(" ");
  }
}

/** By `why` of the engine. */
const UNFINISHED: Readonly<Record<WhyUnfinished, (name: string) => string>> = {
  stopped: DRAFT.stopped,
  too_long: DRAFT.tooLong,
  declined: DRAFT.declined,
  empty: DRAFT.empty,
  only_tasks: DRAFT.onlyTasks,
  only_question: DRAFT.onlyQuestion,
  failed: DRAFT.failed,
};

/** Only the user can do something about these, and only there. */
const FOR_TALK: readonly WhyUnfinished[] = ["too_long", "only_question"];

/** One way on beside another try, for an agent that isn't on a plan. */
export function wayFrom(
  end: End,
  code: string | undefined,
  provider: string | undefined,
  session: string,
  thread: string | undefined,
): WayOut | undefined {
  const talk = {
    href: placeOf.thread(session, thread),
    label: DRAFT.toConversation,
  };
  if (end.is === "unfinished" && end.why !== "failed")
    return FOR_TALK.includes(end.why) ? talk : undefined;
  const isProxy = provider === LITELLM;
  const model = {
    href: placeOf.agentModel(end.agent, here()),
    label: DRAFT.model,
  };
  switch (code) {
    case "daily_stop":
    case "plan_daily_stop":
      return { href: addressOf("settings", "limits"), label: DRAFT.limits };
    case "limits_not_set":
    case "plan_limits_not_set":
      return { href: placeOf.firstLimits(here()), label: DRAFT.chooseLimits };
    case "no_key":
    case "auth":
    case "bad_key":
      return isProxy
        ? { href: placeOf.litellm, label: DRAFT.litellm }
        : {
            href: placeOf.addKey(provider, here()),
            label: code === "no_key" ? DRAFT.addKey : DRAFT.keys,
          };
    case "no_address":
    case "unreachable":
      return isProxy
        ? { href: placeOf.litellm, label: DRAFT.litellm }
        : undefined;
    case "price_unknown":
      return {
        href: isProxy ? placeOf.litellm : placeOf.agent(end.agent, here()),
        label: DRAFT.price,
      };
    case "context_full":
    case "model_not_chosen":
    case "model_not_found":
      return model;
    case "plan_usage_credits":
      return talk;
    default:
      return undefined;
  }
}
