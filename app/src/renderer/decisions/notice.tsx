// The message with which Goober tells the agents what the user has decided. What
// they read has fences and rules in it that are there for them. Whoever looks at
// the conversation gets the same in a few words.

import type { DecisionNotice } from "@goober/protocol";
import { written } from "../identifiers/names.tsx";
import { Said } from "../inbox/quote.tsx";
import { useDecisionBlock } from "../tasks/data/blocks.ts";
import { useDecision } from "./data/decisions.ts";
import { TOLD } from "./words.ts";
import "./decisions.css";

/**
 * Whether all that it says is right above it: the question was asked there, and has
 * the answer that the agents are told here. Then nobody has to read it twice. The
 * same goes for one that follows a message with the very same news, in `told`.
 */
export function useIsAbove(
  { decision_id, said, answer }: DecisionNotice,
  session_id: string,
  above: string | undefined,
  told: DecisionNotice | null | undefined,
): boolean {
  const asked = useDecisionBlock({ id: above ?? "", session_id })?.decision;
  const decision = useDecision(decision_id);
  const now = decision?.answers.find(
    ({ position }) => position === decision.decided?.position,
  );
  if (
    told?.decision_id === decision_id &&
    (told.said === "decided" || told.said === "changed")
  )
    return (
      said === "decided" &&
      answer !== null &&
      told.answer !== null &&
      written(told.answer) === written(answer)
    );
  return (
    said === "decided" &&
    asked?.id === decision_id &&
    now !== undefined &&
    answer !== null &&
    written(now.text) === written(answer)
  );
}

export const Notice = ({
  of: { said, question, answer },
}: {
  of: DecisionNotice;
}) => (
  <div className="decision-notice" data-said={said}>
    <p className="soft">
      {TOLD[said]} <Said of={written(question)} />
    </p>
    {answer !== null && (
      <p className="decision-answer">
        <Said of={written(answer)} />
      </p>
    )}
  </div>
);
