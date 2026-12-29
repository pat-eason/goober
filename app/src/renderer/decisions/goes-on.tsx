// Whether an agent goes on once the user has answered. An agent that asked waits for
// that, so it goes on unless the user says otherwise. It costs money, as every reply
// does, so what it costs stands beside it, and only a click on an answer does it.

import type { Decision, DecisionNotice, Session } from "@goober/protocol";
import { useState } from "react";
import { plainName } from "../identifiers/names.tsx";
import { type AgentEntry, useAll, useOne } from "../nav/data/workspace.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { answerAnew, useDecision } from "./data/decisions.ts";
import { usePrice } from "./data/price.ts";
import { goesOn, priceOf } from "./words.ts";
import "./decisions.css";

/** Who can reply to it, and what that costs at most. */
function useHelper(decision: Decision | undefined) {
  const session = useOne("sessions", decision?.session_id ?? "");
  const agents = useAll("agents");
  const isThere =
    session?.state === "open" &&
    (decision?.thread_id === null || decision?.thread_status === "open");
  const id = isThere
    ? replier(session, decision?.asked_by.agent_id ?? null, agents)
    : undefined;
  const agent = agents.get(id ?? "");
  const price = usePrice(decision?.id ?? "", agent?.id);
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

export interface GoesOn {
  name: string;
  /** Undefined when the user doesn't want it to. */
  agent: string | undefined;
  /** What it costs at most, once that is known. */
  price: string | undefined;
  set: (isOn: boolean) => void;
}

/**
 * What the user chose last, for the questions that come after it. So whoever only
 * wants to decide says it once, and has the number keys from then on.
 */
let wanted = true;

/** Undefined where nobody can go on. */
export function useGoesOn(decision: Decision | undefined): GoesOn | undefined {
  const helper = useHelper(decision);
  const [usual] = useState(() => wanted);
  const [chosen, choose] = useState<boolean>();
  if (!decision || !helper) return undefined;
  // Nobody waits for the answer to a question that the user has written down.
  const isWaiting = decision.asked_by.kind === "agent";
  const isOn = chosen ?? (isWaiting && usual);
  return {
    name: plainName(helper.agent.name),
    agent: isOn ? helper.agent.id : undefined,
    price: helper.price && priceOf(helper.price),
    set: (isOn) => {
      if (isWaiting) wanted = isOn;
      choose(isOn);
    },
  };
}

export const GoesOnBox = ({
  of: { name, agent, price, set },
}: {
  of: GoesOn;
}) => (
  <label className="decision-lets">
    <input
      type="checkbox"
      checked={agent !== undefined}
      onChange={({ target }) => set(target.checked)}
    />
    <span>
      {goesOn(name)}
      {agent !== undefined && price !== undefined && (
        <span className="note">{price}</span>
      )}
    </span>
  </label>
);

/**
 * Below the message that told the agents, while it is the last one: nobody goes on
 * from there by themselves. It is told the same answer again, and replies to that.
 */
export function GoOnNow({
  of,
  message,
}: {
  of: DecisionNotice;
  message: string;
}) {
  const decision = useDecision(of.decision_id);
  const helper = useHelper(decision);
  const { busy, problem, run } = useAction("Not sent.");
  if (
    decision?.state !== "decided" ||
    decision.told?.message_id !== message ||
    of.goes_on_with !== null ||
    !helper
  )
    return null;
  const { agent, price } = helper;
  const position = decision.decided?.position ?? 0;
  return (
    <div className="decision-go-on">
      <Button
        busy={busy}
        onClick={() =>
          void run(async () => {
            await answerAnew(decision, { position }, agent.id);
          })
        }
      >
        {goesOn(plainName(agent.name))}
      </Button>
      {price && <span className="note">{priceOf(price)}</span>}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
