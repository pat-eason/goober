// What things cost: one reply, a session, and today. Amounts come from the
// engine's books as they are, and are never added up here.

import type { Cost, UsageSession } from "@goober/protocol";
import { useCallback } from "react";
import { useLimits } from "../nav/data/workspace.ts";
import { formatDollars, roundDollars, showDollars } from "../settings/money.ts";
import { call } from "../shell/engine.ts";
import { addressOf } from "../shell/routes.ts";
import { useAmount, useToday } from "./data/talk.ts";

/**
 * A cost at a glance. All of its digits are there for whoever points at it, and
 * beside it once the keyboard is in the message.
 */
export function Amount({ micro }: { micro: number }) {
  const [short, exact] = [roundDollars(micro), showDollars(micro)];
  if (short === exact) return <span className="amount">{short}</span>;
  return (
    <span className="amount" title={`Exactly ${exact}`}>
      {short}
      <span className="exact">, exactly {exact}</span>
    </span>
  );
}

/** Of one reply. */
export function ReplyCost({ cost }: { cost: Cost }) {
  const { micro_usd, basis } = cost;
  if (micro_usd === null)
    return <span title="Goober has no price for this model">Cost unknown</span>;
  if (basis === "measured") return <Amount micro={micro_usd} />;
  return (
    <span title="The provider did not say everything that it used">
      At most <Amount micro={micro_usd} />
    </span>
  );
}

const replies = (count: number) =>
  `${count} ${count === 1 ? "reply has" : "replies have"} no known price`;

/**
 * Of everything in a session, with its threads. While somebody is writing, the
 * engine counts the most that this can cost.
 */
export function SessionCost({
  session,
  writing,
}: {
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
  if (cost_micro_usd === 0 && unpriced === 0) return null;
  return (
    <span
      className="session-cost"
      title={`This session has cost ${writing ? "up to " : ""}${showDollars(cost_micro_usd)}${unpriced > 0 ? `, and ${replies(unpriced)}` : ""}`}
    >
      {writing && "up to "}
      {roundDollars(cost_micro_usd)}
      {unpriced > 0 && " and more"}
    </span>
  );
}

/** Everything that the engine spent today, beside the limit if there is one. */
export function TodayMeter() {
  const today = useToday();
  const limit = useLimits()?.daily_stop;
  if (today === undefined) return null;
  const { spent_micro_usd: spent, reserved_micro_usd, unpriced } = today;
  const most = limit !== null && limit !== "off" ? limit?.micro_usd : undefined;
  const more = [
    reserved_micro_usd > 0 &&
      `Up to ${showDollars(reserved_micro_usd)} more is set aside for what is being written now.`,
    unpriced > 0 && `${replies(unpriced)}, and is not in this.`,
  ].filter((each) => each !== false);
  return (
    <a
      className="today"
      href={addressOf("settings", "limits")}
      title={[`Spent today: ${showDollars(spent)}.`, ...more].join(" ")}
    >
      <span className="soft">Today</span>
      {most !== undefined && (
        <meter
          className="meter"
          aria-label="Spent today"
          min={0}
          max={most}
          value={Math.min(spent, most)}
        />
      )}
      <span className="code">
        {roundDollars(spent)}
        {/* With its cents, as the amount beside it has them. */}
        {most !== undefined && ` of $${formatDollars(most)}`}
        {unpriced > 0 && " and more"}
      </span>
    </a>
  );
}
