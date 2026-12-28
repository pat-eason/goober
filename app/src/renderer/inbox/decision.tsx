// A question of a plan, with its answers. Agents and tools have written all of
// it, so each text is a quote with its writer. No answer looks better than
// another one, also not the one that whoever asked would take: that is said
// after all of them.

import type {
  Decision,
  DecisionAnswer,
  DecisionWriter,
  InboxItem,
} from "@goober/protocol";
import type { KeyboardEvent, RefObject } from "react";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { CLICK_ONLY } from "../reading/words.ts";
import { AnswerButton, type Answering } from "./answers.tsx";
import { TO_READ_MS, useTimeToLook } from "./look.ts";
import { Quote, Words } from "./quote.tsx";
import { isByOne, KEYS, NOBODY_GOES_ON, wroteAll } from "./words.ts";

/** Who asked or wrote something. Of a tool Goober knows no name here. */
export function Writer({
  of: { kind, agent_id },
  first = true,
}: {
  of: DecisionWriter;
  /** Whether a sentence begins with it. */
  first?: boolean;
}) {
  const agent = useAll("agents").get(agent_id ?? "");
  switch (kind) {
    case "user":
      return first ? "You" : "you";
    case "assistant":
      return "Goober's assistant";
    case "outside":
      return first ? "An outside tool" : "an outside tool";
    case "agent":
      if (agent !== undefined) return <Name of={agent.name} />;
      return first ? "An agent" : "an agent";
  }
}

/**
 * Nobody checks whose idea something is, so it is what the writer says, and the
 * picture of the other agent is not beside it.
 */
function Origin({
  answer,
  isKnown,
}: {
  answer: DecisionAnswer;
  isKnown: boolean;
}) {
  const { written_by, named_agent_id } = answer;
  const named = useAll("agents").get(named_agent_id ?? "");
  if (named === undefined) {
    if (isKnown) return null;
    return (
      <p className="note">
        Written by <Writer of={written_by} first={false} />
      </p>
    );
  }
  return (
    <p className="note">
      {isKnown ? (
        <>
          <Writer of={written_by} /> says
        </>
      ) : (
        <>
          Written by <Writer of={written_by} first={false} />, who says
        </>
      )}{" "}
      it is {plainName(named.name)}'s idea
    </p>
  );
}

export function DecisionBody({
  item,
  decision,
  answering,
}: {
  item: InboxItem;
  decision: Decision;
  answering: Answering;
}) {
  const { answers, opinion, asked_by } = decision;
  // Where the conversation is that asked. A thread that was let go is nowhere.
  const { session_id } = item.about;
  const byOne = isByOne(decision);
  const why = written(opinion?.why);
  const does = item.answers[0]?.does;
  return (
    <>
      <ol className="waiting-answers">
        {answers.map((answer) => {
          const { position, text } = answer;
          const offer = item.answers.find(
            ({ answer }) =>
              typeof answer === "object" && answer.choose === position,
          );
          return (
            <li key={position}>
              <span className="waiting-number" aria-hidden="true">
                {position}
              </span>
              <div className="waiting-answer">
                <p>
                  <Words of={written(text)} />
                </p>
                <Origin answer={answer} isKnown={byOne} />
              </div>
              {offer && (
                <AnswerButton
                  item={item}
                  answer={offer.answer}
                  answering={answering}
                >
                  {offer.label}
                </AnswerButton>
              )}
            </li>
          );
        })}
      </ol>
      {opinion && (
        <div className="waiting-opinion">
          <p>
            <Writer of={asked_by} /> would take answer {opinion.take}
            {why === "" ? "." : ", because:"}
          </p>
          {why !== "" && <Quote text={why} />}
        </div>
      )}
      {does !== undefined && (
        <p className="note">
          {does}
          {session_id !== null && ` ${NOBODY_GOES_ON}`}
        </p>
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

/**
 * The number keys, for as long as the keyboard is in the item. `block` is all
 * that has to be read before one of them counts.
 */
export function useNumbers(
  block: RefObject<HTMLElement | null>,
  item: InboxItem,
  { busy, give, tooEarly }: Answering,
) {
  const { isReady, check } = useTimeToLook(
    block,
    `${item.id} ${item.version}`,
    TO_READ_MS,
  );
  const offered = item.answers.filter(
    ({ answer }) => typeof answer === "object",
  ).length;
  // What was read can have been put there for an agent to repeat it, so nobody
  // chooses by a key that was meant for something else.
  const isClickOnly =
    "decision" in item.detail && item.detail.decision.after_reading === true;
  const count = isClickOnly ? 0 : offered;
  const onKeyDown = (event: KeyboardEvent) => {
    const { key, repeat } = event;
    if (!/^[1-9]$/.test(key) || Number(key) > count) return;
    if (!isPlain(event, key)) return;
    event.preventDefault();
    // One that is held since the item before belongs to that one.
    if (repeat || busy) return;
    if (check()) give({ choose: Number(key) });
    else tooEarly();
  };
  return {
    onKeyDown,
    /** What they do right now. Undefined where nothing can be chosen. */
    hint:
      offered === 0
        ? undefined
        : isClickOnly
          ? CLICK_ONLY
          : KEYS[isReady ? "ready" : "early"](count),
  };
}

const FIELDS = "input, textarea, select, [contenteditable]";

/** This key and no other with it, and nobody is writing something. */
export function isPlain(event: KeyboardEvent, key: string): boolean {
  const { metaKey, ctrlKey, altKey, shiftKey, target } = event;
  if (metaKey || ctrlKey || altKey || shiftKey || event.key !== key)
    return false;
  return !(target instanceof Element && target.matches(FIELDS));
}
