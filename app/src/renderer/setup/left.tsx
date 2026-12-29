// What is left before an agent can answer for the first time: what is done, the
// one thing to do now, and what comes after that. Every step leads to the screen
// that has it anyway. From there it goes straight on to the next one that is
// missing, and back to here for whoever wants to stop: see go-on.tsx.

import {
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
} from "react";
import { useDraft } from "../chat/data/talk.ts";
import { WhatIs } from "../guide/link.tsx";
import { NEW } from "../home/new-session.ts";
import { isWanted } from "../inbox/view.ts";
import { announce, focusAfterOpening } from "../settings/parts/messages.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import { leaveFor } from "./go-on.tsx";
import "./setup.css";
import { countDone } from "./steps.ts";
import { type Open, STEP_NAMES, useWords } from "./words.ts";

const NUMBERS = ["No", "One", "Two", "Three", "Four"];

/** "Two more steps, and an agent can answer you." */
export function whatIsLeft(done: number, all: number): string {
  const left = all - done;
  const more = done === 0 ? "" : " more";
  return `${NUMBERS[left]}${more} ${left === 1 ? "step" : "steps"}, and an agent can answer you.`;
}

const Tick = () => (
  <Icon>
    <path d="M3.500 8.500 6.500 11.500 12.500 5" />
  </Icon>
);

const SAID = { done: "Done", next: "Next", later: "After that" };

/** In place of the message box on Home, while something is missing. */
export function SetupLeft({
  setup,
  who,
  isAside,
}: {
  setup: Open;
  who: ReactNode;
  /** The user has come for something else on Home, and has the keyboard there. */
  isAside: boolean;
}) {
  const { steps } = setup;
  const words = useWords(setup);
  const heading = useId();
  const next = useRef<HTMLAnchorElement>(null);
  const waits = useDraft(NEW).trim() !== "";
  const done = countDone(steps);
  const left = whatIsLeft(done, steps.length);
  const goOn = useEffectEvent(() => {
    if (!isAside && !isWanted()) focusAfterOpening(next.current);
  });
  useEffect(() => {
    // Whoever comes back from one step goes on with the next. Not when the app
    // opens: nobody asked for anything yet.
    if (location.hash === "") return;
    goOn();
    announce(left);
  }, [left]);
  return (
    <section className="home-card setup" aria-labelledby={heading}>
      <header className="setup-head-line">
        <h1 className="home-greeting" id={heading}>
          Hi{who}. {left}
        </h1>
        <span className="note">
          {done} of {steps.length} done
        </span>
      </header>
      <p className="setup-lead">
        {waits
          ? "What you wrote is kept. You can send it from here after that."
          : "Then you write here, and the session starts."}
      </p>
      <ol className="setup-steps">
        {steps.map(({ id, state }) => {
          const { done, change, why, action, href } = words[id];
          const name = STEP_NAMES[id];
          return (
            <li key={id} data-step={id} data-state={state}>
              <span className="setup-mark">{state === "done" && <Tick />}</span>
              <div className="setup-about">
                <p>
                  <span className="setup-name">{name}</span>{" "}
                  <span className="note">{SAID[state]}</span>
                </p>
                <p className="note">{state === "done" ? done : why}</p>
              </div>
              {state === "done" && (
                <ButtonLink
                  weight="quiet"
                  href={change}
                  aria-label={`Change ${name.toLowerCase()}`}
                >
                  Change
                </ButtonLink>
              )}
              {state === "next" && (
                <ButtonLink
                  weight="main"
                  href={href}
                  ref={next}
                  onClick={() => leaveFor(setup)}
                >
                  {action}
                </ButtonLink>
              )}
            </li>
          );
        })}
      </ol>
    </section>
  );
}

/** Below the list, or below the message box once everything is there. */
export function SetupNote({ setup: { steps } }: { setup: Open }) {
  if (countDone(steps) < steps.length)
    return (
      <p className="note setup-note">
        You can change all of this later in Settings. <WhatIs />
      </p>
    );
  return (
    <section className="setup-note" aria-label="Before the first answer">
      <p className="note">Everything is there. Write above to begin.</p>
      <ul className="setup-done">
        {steps.map(({ id }) => (
          <li key={id} data-step={id} data-state="done">
            <span className="setup-mark">
              <Tick />
            </span>
            {STEP_NAMES[id]} <span className="note">Done</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
