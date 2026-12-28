// What things cost: one reply, a session, and today. Amounts come from the
// engine's books as they are, and are never added up here.

import type { Cost, UsageSession } from "@goober/protocol";
import { Fragment, useCallback } from "react";
import { pairOf, usedToday } from "../nav/data/limits.ts";
import { useLimits } from "../nav/data/workspace.ts";
import { useFacts } from "../providers/place-facts.ts";
import { COUNTS_AS, inFull } from "../settings/limit-units.ts";
import { roundDollars, showDollars, spentDollars } from "../settings/money.ts";
import { COMPANIES } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { addressOf } from "../shell/routes.ts";
import { PLAN_NAMES } from "../tools/names.ts";
import type { Conversation } from "./data/conversation.ts";
import { useAmount, useToday } from "./data/talk.ts";
import {
  COST_UNKNOWN,
  sayDollars,
  sayRequests,
  soFar,
  unitsToday,
} from "./today.ts";

/**
 * A cost at a glance. All of its digits are there for whoever points at it, and
 * beside it once the keyboard is in the message.
 */
export function Amount({
  micro,
  isMost = false,
}: {
  micro: number;
  /** It says "at most" beside it. */
  isMost?: boolean;
}) {
  const short = isMost ? roundDollars(micro) : spentDollars(micro);
  const exact = showDollars(micro);
  if (short === exact) return <span className="amount">{short}</span>;
  return (
    <span className="amount" title={`Exactly ${exact}`}>
      {short}
      <span className="exact">, exactly {exact}</span>
    </span>
  );
}

const PLAN_OR_CREDITS = `${COMPANIES.openai} takes this from your ${PLAN_NAMES.chatgpt} plan or your credits and doesn't say which`;

/** A plan is there for it, and has paid for nothing when nothing came. */
export const isForPlan = ({ basis }: Cost): boolean =>
  basis === "plan" || basis === "plan_or_credits";

/** Of one reply. */
export function ReplyCost({ cost }: { cost: Cost }) {
  const { micro_usd, basis } = cost;
  if (basis === "plan")
    return <span title="Your plan pays for this reply">On your plan</span>;
  if (basis === "plan_or_credits")
    return <span title={PLAN_OR_CREDITS}>Plan or credits</span>;
  if (micro_usd === null)
    // It has no price, or a plan may not have paid. Only the engine knows which.
    return (
      <span title="Goober can't see what this reply cost">Cost unknown</span>
    );
  if (basis === "measured") return <Amount micro={micro_usd} />;
  return (
    <span title="The provider did not say everything that it used">
      At most <Amount micro={micro_usd} isMost />
    </span>
  );
}

/** A model without a price, or usage credits: nobody says what those cost. */
const cantSee = (count: number) =>
  `Goober can't see what ${count} ${count === 1 ? "reply" : "replies"} cost`;

/**
 * Of everything in a session, with its threads. While somebody is writing, the
 * engine counts the most that this can cost.
 */
export function SessionCost({
  conversation,
  session,
  writing,
}: {
  /** The main line, in which each reply says what it has cost. */
  conversation: Conversation;
  session: string;
  writing: boolean;
}) {
  const ask = useCallback(
    () => call("usage.session", { id: session }),
    [session],
  );
  const used: UsageSession | undefined = useAmount(ask);
  if (used === undefined) return null;
  const { cost_micro_usd, unpriced } = used;
  // What a plan paid for is counted, and has no price to say here.
  if (cost_micro_usd === 0 && unpriced === 0) return null;
  // One reply is all that it was for, and says so itself.
  const costs = [...conversation.messages()].flatMap(({ cost }) => cost ?? []);
  if (
    !writing &&
    unpriced === 0 &&
    costs.length === 1 &&
    costs[0]?.micro_usd === cost_micro_usd
  )
    return null;
  // Nothing that is known is not the same as nothing.
  const isKnown = cost_micro_usd > 0;
  const said = [
    isKnown &&
      `This session has cost ${writing ? "up to " : ""}${showDollars(cost_micro_usd)}`,
    unpriced > 0 &&
      `${cantSee(unpriced)}${isKnown ? ", so there is more" : ""}`,
  ];
  return (
    <span
      className="session-cost"
      title={said.filter((each) => each !== false).join(". ")}
    >
      <span className="word">Session</span>{" "}
      <span className="code">
        {isKnown && writing && "up to "}
        {isKnown ? soFar(cost_micro_usd, unpriced, writing) : COST_UNKNOWN}
      </span>
    </span>
  );
}

/** Each beside its limit, if there is one. */
export function TodayMeter() {
  const today = useToday();
  const limits = useLimits();
  const facts = useFacts({ look: false });
  if (today === undefined) return null;
  const units = unitsToday(today, limits, facts);
  if (units.length === 0) return null;
  const { spent_micro_usd: spent, reserved_micro_usd, unpriced } = today;
  const said = {
    requests: [
      `Requests to a plan today: ${inFull(today.plan_requests)}.`,
      COUNTS_AS,
    ],
    dollars: [
      `Spent today: ${showDollars(spent)}.`,
      reserved_micro_usd > 0 &&
        `Up to ${showDollars(reserved_micro_usd)} more is set aside for what is being written now.`,
      unpriced > 0 && `${cantSee(unpriced)}, so that is not in this.`,
    ].filter((each) => each !== false),
  };
  return (
    <a
      className="today"
      href={addressOf("settings", "limits")}
      title={units.flatMap((unit) => said[unit]).join(" ")}
    >
      <span className="soft">Today</span>
      {units.map((unit) => {
        const stop = limits && pairOf(limits, unit)[1];
        const most =
          !stop || stop === "off"
            ? undefined
            : "micro_usd" in stop
              ? stop.micro_usd
              : stop.requests;
        const used = usedToday(today, unit);
        return (
          <Fragment key={unit}>
            {most !== undefined && (
              <meter
                className="meter"
                aria-label={
                  unit === "dollars"
                    ? "Spent today"
                    : "Requests to a plan today"
                }
                min={0}
                max={most}
                value={Math.min(used, most)}
              />
            )}
            <span className="code">
              {unit === "dollars"
                ? sayDollars(spent, unpriced, most)
                : sayRequests(used, most)}
            </span>
          </Fragment>
        );
      })}
    </a>
  );
}
