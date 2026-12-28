// The buttons of an item. Each one does one thing, and it takes one click or
// Return on it. None has the keyboard by itself, and none is there for longer
// than the version of the item that it was drawn for.

import type { InboxAnswer, InboxItem } from "@goober/protocol";
import { type ReactNode, useId, useRef } from "react";
import { Button } from "../settings/parts/parts.tsx";
import { TO_PRESS_MS, useTimeToLook } from "./look.ts";
import { spends } from "./words.ts";

export interface Answering {
  /** While one is on its way there is no other. */
  busy: boolean;
  give: (answer: InboxAnswer) => void;
  /** Somebody has pressed one before they could see it. */
  tooEarly: () => void;
}

/** A button that counts once it has been in view for a moment. */
export function AnswerButton({
  what,
  answer,
  weight = "second",
  describedBy,
  answering: { busy, give, tooEarly },
  children,
}: {
  /** Another one when the button is for something else by now. */
  what: string;
  answer: InboxAnswer;
  weight?: "main" | "second";
  describedBy?: string | undefined;
  answering: Answering;
  children: ReactNode;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  const { isReady, check } = useTimeToLook(ref, what, TO_PRESS_MS);
  return (
    <Button
      ref={ref}
      weight={weight}
      busy={busy}
      aria-describedby={describedBy}
      data-answer={typeof answer === "object" ? answer.choose : answer}
      data-ready={isReady || undefined}
      onKeyDown={(event) => {
        // Return clicks for as long as it is held.
        if (event.repeat && event.key === "Enter") event.preventDefault();
      }}
      onClick={(event) => {
        // The second half of a double click was meant for what was here before.
        if (event.detail > 1) return;
        if (check()) give(answer);
        else tooEarly();
      }}
    >
      {children}
    </Button>
  );
}

/** All that can be said to an item, with what each does. Not for decisions. */
export function Answers({
  item,
  answering,
  children,
}: {
  item: InboxItem;
  answering: Answering;
  /** The ways to somewhere else, after the answers. */
  children: ReactNode;
}) {
  const id = useId();
  const { answers, detail } = item;
  const asked =
    "spending" in detail && item.kind === "burst_asks"
      ? detail.spending.question
      : undefined;
  // What a plan pays for has no amount. The text beside it has the number.
  const most = asked?.plan ? undefined : asked?.reserve_micro_usd;
  return (
    <>
      {answers.length > 0 && (
        <ul className="waiting-does">
          {answers.map(({ label, does }, at) => (
            <li key={label} id={`${id}-${at}`}>
              <b>{label}:</b> {does}
            </li>
          ))}
        </ul>
      )}
      <div className="buttons">
        {answers.map(({ answer, label }, at) => (
          <AnswerButton
            key={label}
            what={`${item.id} ${item.version}`}
            answer={answer}
            // No answer looks better than another one.
            weight={answers.length === 1 ? "main" : "second"}
            describedBy={`${id}-${at}`}
            answering={answering}
          >
            {answer === "go_on" && most !== undefined
              ? spends(label, most)
              : label}
          </AnswerButton>
        ))}
        {children}
      </div>
    </>
  );
}
