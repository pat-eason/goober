// The first look at Home, for somebody to whom Goober is new. It asks for the piece
// of work and nothing else. What an agent needs before it can answer is asked for
// after that, one thing at a time, and stands small below the box with what is done.

import { useEffect, useState } from "react";
import { GUIDE_NAME, guideAt } from "../guide/ideas.ts";
import { placeOf } from "../nav/places.ts";
import { CheckIcon } from "../shell/icons.tsx";
import { RUNNABLE, TOOL_NAMES } from "../tools/names.ts";
import "./setup.css";
import { countDone, type StepId } from "./steps.ts";
import { type Open, STEP_NAMES, useWords } from "./words.ts";

const TOOLS = new Intl.ListFormat("en", { type: "disjunction" }).format(
  RUNNABLE.map((tool) => TOOL_NAMES[tool]),
);

export const FIRST = {
  asks: "What are you working on?",
  /** What comes of it. */
  lead: `Talk a change through with agents, make a plan, and send it to ${TOOLS}. You review what it changes.`,
  hint: "Discounted carts are sometimes a cent out",
  /** On the button, as long as something is missing. */
  plan: "Plan this",
  /** For whoever presses it before there is anything to plan. */
  empty: "Write what you're working on first. One sentence is enough.",
  /** Once nothing is missing any more. */
  ready: (who: string) => `That's all Goober needs. ${who} answers you.`,
  /** The same with the agent that Goober makes, which the user hasn't met yet. */
  offered: (who: string) =>
    `That's all Goober needs. ${who} asks what's unclear and works out a plan with you.`,
  /** Before what is missing. */
  needs: "Goober will ask for",
  tool: "Open a coding tool",
} as const;

export const isLeft = ({ steps }: Open): boolean =>
  countDone(steps) < steps.length;

/** What was done when the user looked at it last. Nobody has yet: undefined. */
let seen: readonly StepId[] | undefined;

/** Those that were done since then. Only they are drawn in front of the user. */
function useNews(done: readonly StepId[]): readonly StepId[] {
  const [news] = useState(() =>
    done.filter((id) => seen !== undefined && !seen.includes(id)),
  );
  const all = done.join(" ");
  useEffect(() => {
    seen = all.split(" ") as StepId[];
  }, [all]);
  return news;
}

/** What is there and what isn't, and the two other ways to begin. */
export function FirstBelow({ setup }: { setup: Open }) {
  const { steps, there } = setup;
  const words = useWords(setup);
  const news = useNews(
    steps.flatMap(({ id, state }) => (state === "done" ? [id] : [])),
  );
  return (
    <div className="first-below">
      <div className="first-needs">
        {/* It is the name of the list, for whoever doesn't see it. */}
        {isLeft(setup) && <span aria-hidden="true">{FIRST.needs}</span>}
        <ul className="first-steps" aria-label={FIRST.needs}>
          {steps.map(({ id, state }) => {
            const name = STEP_NAMES[id];
            const isDone = state === "done";
            return (
              <li
                key={id}
                data-step={id}
                data-state={state}
                data-new={news.includes(id) || undefined}
              >
                <span className="setup-mark">{isDone && <CheckIcon />}</span>
                <span>
                  {name}
                  <span className="unseen">
                    {isDone ? ", done" : ", missing"}
                  </span>
                </span>
                {isDone && (
                  <a
                    href={words[id].change}
                    title={words[id].done}
                    aria-label={`Change ${name.toLowerCase()}`}
                  >
                    Change
                  </a>
                )}
              </li>
            );
          })}
        </ul>
      </div>
      <div className="first-ways">
        <a
          href={
            there.project === undefined
              ? placeOf.newProjectWithTool
              : placeOf.newIn(there.project)
          }
        >
          {FIRST.tool}
        </a>
        <a href={guideAt()}>{GUIDE_NAME}</a>
      </div>
    </div>
  );
}
