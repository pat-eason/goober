// A question with its answers, wherever it stands: on Home, under the message that
// asked it, and in the plan. Agents and tools have written all of it, so each text
// is a quote with its writer. No answer looks better than another one, also not
// the one that whoever asked would take: that is said after all of them.

import type {
  Decision,
  DecisionAnswer,
  DecisionWriter,
} from "@goober/protocol";
import type { KeyboardEvent, ReactNode, RefObject } from "react";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { TO_READ_MS, useTimeToLook } from "../inbox/look.ts";
import { Quote, Said } from "../inbox/quote.tsx";
import { isByOne, KEYS } from "../inbox/words.ts";
import { useAll } from "../nav/data/workspace.ts";
import { CLICK_ONLY } from "../reading/words.ts";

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

/** What there is to choose from, each with its button. */
export function AnswerList({
  decision,
  chosen,
  button,
}: {
  decision: Decision;
  /** The answer that counts now. */
  chosen?: number | undefined;
  button: (position: number) => ReactNode;
}) {
  const byOne = isByOne(decision);
  return (
    <ol className="waiting-answers">
      {decision.answers.map((answer) => {
        const { position, text } = answer;
        return (
          <li key={position} data-chosen={position === chosen || undefined}>
            <span className="waiting-number" aria-hidden="true">
              {position}
            </span>
            <div className="waiting-answer">
              <p>
                <Said of={written(text)} />
              </p>
              <Origin answer={answer} isKnown={byOne} />
            </div>
            {button(position)}
          </li>
        );
      })}
    </ol>
  );
}

/** What whoever asked would take. It is theirs, and stands after all answers. */
export function Opinion({
  of: { opinion, asked_by },
  isShort = false,
}: {
  of: Decision;
  /** In one paragraph, where everything around it is from the same writer. */
  isShort?: boolean;
}) {
  if (!opinion) return null;
  const why = written(opinion.why);
  if (isShort)
    return (
      <p className="soft">
        <Writer of={asked_by} /> would take answer {opinion.take}
        {why === "" ? (
          "."
        ) : (
          <>
            , because: <Said of={why} />
          </>
        )}
      </p>
    );
  return (
    <div className="waiting-opinion">
      <p>
        <Writer of={asked_by} /> would take answer {opinion.take}
        {why === "" ? "." : ", because:"}
      </p>
      {why !== "" && <Quote text={why} />}
    </div>
  );
}

/**
 * The number keys, for as long as the keyboard is in it. `block` is all that has
 * to be read before one of them counts.
 */
export function useNumbers(
  block: RefObject<HTMLElement | null>,
  {
    what,
    offered,
    goesOn,
    decision,
    busy,
    choose,
    tooEarly,
  }: {
    /** Another one when there is something else to read. */
    what: string;
    /** How many answers can be chosen. */
    offered: number;
    /**
     * The name of the agent that goes on with the answer. That costs money, so it
     * takes a click.
     */
    goesOn: string | undefined;
    decision: Decision | undefined;
    busy: boolean;
    choose: (position: number) => void;
    tooEarly: () => void;
  },
) {
  const { isReady, check } = useTimeToLook(block, what, TO_READ_MS);
  // What was read can have been put there for an agent to repeat it, so nobody
  // chooses by a key that was meant for something else.
  const isClickOnly = decision?.after_reading === true;
  const count = isClickOnly || goesOn !== undefined ? 0 : offered;
  const onKeyDown = (event: KeyboardEvent) => {
    const { key, repeat } = event;
    if (!/^[1-9]$/.test(key) || Number(key) > count) return;
    if (!isPlain(event, key)) return;
    event.preventDefault();
    // One that is held since the one before belongs to that.
    if (repeat || busy) return;
    if (check()) choose(Number(key));
    else tooEarly();
  };
  return {
    onKeyDown,
    /** What they do right now. Undefined where nothing can be chosen. */
    hint:
      offered === 0 ? undefined : isClickOnly ? (
        CLICK_ONLY
      ) : goesOn !== undefined ? (
        KEYS.off(goesOn)
      ) : (
        // It keeps the room of what is said first. Otherwise the block would move
        // when it is ready, and by that it would not be ready any more.
        <span className="keys-hint" data-first={KEYS.early(count)}>
          <span>{KEYS[isReady ? "ready" : "early"](count)}</span>
        </span>
      ),
  };
}

/** Nobody writes a number into a box that is only ticked. */
const FIELDS =
  'input:not([type="checkbox"]), textarea, select, [contenteditable]';

/** This key and no other with it, and nobody is writing something. */
export function isPlain(event: KeyboardEvent, key: string): boolean {
  const { metaKey, ctrlKey, altKey, shiftKey, target } = event;
  if (metaKey || ctrlKey || altKey || shiftKey || event.key !== key)
    return false;
  return !(target instanceof Element && target.matches(FIELDS));
}
