// What is left before an agent can answer for the first time: what is done, the
// one thing to do now, and what comes after that. Every step leads to the screen
// that has it anyway, and that one leads back here.

import type { SpendLimits } from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
} from "react";
import { useDraft } from "../chat/data/talk.ts";
import { NEW } from "../home/new-session.ts";
import { plainName } from "../identifiers/names.tsx";
import { isWanted } from "../inbox/view.ts";
import { useAll } from "../nav/data/workspace.ts";
import { HOME, placeOf } from "../nav/places.ts";
import { useKnownModels } from "../providers/model-list.tsx";
import { modelName } from "../providers/model-names.ts";
import { showDollars } from "../settings/money.ts";
import { announce, focusAfterOpening } from "../settings/parts/messages.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { LITELLM, providerName } from "../settings/providers.ts";
import { Icon } from "../shell/icons.tsx";
import { addressOf } from "../shell/routes.ts";
import { type Setup, useSetup } from "./data.ts";
import "./setup.css";
import { countDone, type StepId } from "./steps.ts";

const list = new Intl.ListFormat("en");
const BACK = [HOME];

type Open = Extract<Setup, { state: "open" }>;

const NAMES: Record<StepId, string> = {
  limits: "Spending limits",
  project: "A project",
  model: "A model for chat",
  agent: "An agent",
};

const NUMBERS = ["No", "One", "Two", "Three", "Four"];

/** "Two more steps, and an agent can answer you." */
export function whatIsLeft(done: number, all: number): string {
  const left = all - done;
  const more = done === 0 ? "" : " more";
  return `${NUMBERS[left]}${more} ${left === 1 ? "step" : "steps"}, and an agent can answer you.`;
}

/** "Ask at $2, stop at $10 a day." */
export function sayLimits({ burst_ask: ask, daily_stop: stop }: SpendLimits) {
  const [asks, stops] = [ask, stop].map((limit) =>
    limit === null || limit === "off"
      ? undefined
      : showDollars(limit.micro_usd),
  );
  if (asks && stops) return `Ask at ${asks}, stop at ${stops} a day.`;
  if (asks) return `Ask at ${asks}. Nothing stops the day.`;
  if (stops) return `Stop at ${stops} a day. Goober doesn't ask before that.`;
  return "Both are off, so nothing stops spending.";
}

interface Said {
  /** What it is, when it is done. */
  done: string;
  /** Where it can be changed. */
  change: string;
  /** Why it is needed, before that. */
  why: string;
  /** What to do. */
  action: string;
  href: string;
}

/** The words for each step. The names in them come from the mirror. */
function useWords({ there }: Open): Record<StepId, Said> {
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const agents = useAll("agents");
  const known = useKnownModels();
  const project = projects.get(there.project ?? "");
  const open = [...channels.values()].filter(({ archived }) => !archived);
  const [first] = there.agents;
  const agent = agents.get(first ?? "");
  const companies = there.providers.filter((it) => it !== LITELLM);
  const keys = list.format(companies.map(providerName));
  // Something is there, and nothing can start in it.
  const hidden = projects.size > 0;
  const gone = agents.size > 0;
  return {
    limits: {
      done: there.limits ? sayLimits(there.limits) : "",
      change: addressOf("settings", "limits"),
      why: "Every reply costs money. Say when Goober asks you first, and when it stops for the day.",
      action: "Choose limits",
      href: placeOf.firstLimits(),
    },
    project: {
      done: project
        ? `${plainName(project.name)}, ${
            project.workspace.kind === "worktree"
              ? "with its own copy of the code on a new branch."
              : "in the folder that you chose."
          }`
        : "",
      change: placeOf.projectSettings(project?.id ?? ""),
      why: hidden
        ? "None of your projects is open. Open one again, or make a new one."
        : "What you want to talk about: a folder on this Mac, or a git repository.",
      action: hidden ? "All projects" : "New project",
      href: hidden
        ? placeOf.everything
        : placeOf.newProjectFor(
            open.length === 1 ? open[0]?.id : undefined,
            BACK,
          ),
    },
    model: {
      done:
        companies.length === 0
          ? "Through your own LiteLLM."
          : `Your ${keys} ${companies.length === 1 ? "key is" : "keys are"} in the Mac Keychain.`,
      change: placeOf.addKey(undefined, BACK),
      why: "A key from Anthropic, OpenAI or Fireworks, or a LiteLLM of your own.",
      action: "Add a key",
      href: placeOf.addKey(undefined, BACK),
    },
    agent: {
      done:
        agent === undefined
          ? ""
          : there.agents.length === 1
            ? `${plainName(agent.name)}, with ${modelName(known, agent.provider, agent.model)}.`
            : `${list.format(there.agents.slice(0, 3).map((id) => plainName(agents.get(id)?.name)))}.`,
      change: placeOf.agent(first ?? ""),
      why: gone
        ? "Every agent is archived. Bring one back, or make a new one."
        : "Someone to answer you, with a name and a model.",
      action: gone ? "All agents" : "New agent",
      href: gone ? addressOf("agents") : placeOf.newAgentFor(BACK),
    },
  };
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
          const name = NAMES[id];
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
                <ButtonLink weight="main" href={href} ref={next}>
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
        The rest can wait: a coding tool is only needed when you build. You can
        change all of this later in Settings.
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
            {NAMES[id]} <span className="note">Done</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** For the way back to Home: ", 3 of 4 done". Nothing once that is over. */
export function SetupCount() {
  const setup = useSetup();
  if (setup.state !== "open") return null;
  const { steps } = setup;
  return `, ${countDone(steps)} of ${steps.length} done`;
}
