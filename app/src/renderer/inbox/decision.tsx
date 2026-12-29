// A decision as it is in the inbox: the question with its answers, and what the
// engine says that a choice does.

import type { Decision, InboxItem } from "@goober/protocol";
import { AnswerList, Opinion, Writer } from "../decisions/answers.tsx";
import { type GoesOn, GoesOnBox } from "../decisions/goes-on.tsx";
import { AnswerButton, type Answering } from "./answers.tsx";
import { isByOne, NOBODY_GOES_ON, wroteAll } from "./words.ts";

export function DecisionBody({
  item,
  decision,
  going,
  answering,
}: {
  item: InboxItem;
  decision: Decision;
  /** Undefined where nobody can go on with an answer. */
  going: GoesOn | undefined;
  answering: Answering;
}) {
  // Where the conversation is that asked. A thread that was let go is nowhere.
  const { session_id } = item.about;
  const does = item.answers[0]?.does;
  return (
    <>
      <AnswerList
        decision={decision}
        button={(position) => {
          const offer = item.answers.find(
            ({ answer }) =>
              typeof answer === "object" && answer.choose === position,
          );
          return (
            offer && (
              <AnswerButton
                what={`${item.id} ${item.version}`}
                answer={offer.answer}
                answering={answering}
              >
                {offer.label}
              </AnswerButton>
            )
          );
        }}
      />
      <Opinion of={decision} />
      {does !== undefined && (
        <>
          {going && <GoesOnBox of={going} />}
          <p className="note">
            {does}
            {session_id !== null && going === undefined && ` ${NOBODY_GOES_ON}`}
          </p>
        </>
      )}
    </>
  );
}

/** "Margo asked this and wrote both answers", to go before where it was. */
export const AskedBy = ({ decision }: { decision: Decision }) => (
  <>
    <Writer of={decision.asked_by} /> asked this
    {isByOne(decision) && ` and ${wroteAll(decision.answers.length)}`}
  </>
);
