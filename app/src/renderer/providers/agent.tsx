// How an agent pays that has no key of its own at a company: through the user's
// LiteLLM, or with a plan. The keys are in settings/agents.tsx.

import { useCallback, useEffect } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { placeOf } from "../nav/places.ts";
import { showDollars } from "../settings/money.ts";
import { ButtonLink, Problem, Section } from "../settings/parts/parts.tsx";
import { LITELLM, type PlanId, yourPlan } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import {
  useLimitOn,
  useModels,
  usePlace,
  usePriceChanges,
  useSetup,
} from "./data.ts";
import { useFacts } from "./place-facts.ts";
import {
  CANT_READ,
  countsWords,
  isWithoutTools,
  planAway,
  upper,
} from "./place-words.ts";

/**
 * On a plan nothing has a price, and there is no key to add. What an agent can't do
 * there yet is said here as well, before anybody asks it to.
 */
export function PlanPays({
  name,
  plan,
  back,
}: {
  name: string;
  plan: PlanId;
  /** This page, for the way back to it. */
  back: readonly string[];
}) {
  const facts = useFacts({ look: plan === "claude_plan" });
  const away = planAway(facts, plan);
  return (
    <Section title={`How ${name} pays`}>
      <div className="card">
        <span className="about">
          <span className="about-name">{upper(yourPlan(plan))}</span>
          <span className="note">
            {away
              ? `${away.text} So ${name} can't answer.`
              : countsWords(facts, plan)}
          </span>
          {isWithoutTools(plan) && (
            <span className="note">{CANT_READ(name)}</span>
          )}
        </span>
        <ButtonLink href={placeOf.aPlan(plan, back)}>
          Models and keys
        </ButtonLink>
      </div>
    </Section>
  );
}

/** Where the text of this agent goes, and what that costs. */
export function HowItPays({ name, model }: { name: string; model: string }) {
  const { setup, problem } = useSetup();
  const place = usePlace();
  const models = useModels();
  const limitOn = useLimitOn();
  const ask = useCallback(
    () => call("price.get", { provider: LITELLM, model }),
    [model],
  );
  const { answer, again } = useAnswer(ask);
  const changes = usePriceChanges();
  useEffect(() => {
    if (changes > 0) again();
  }, [changes, again]);
  if (problem !== undefined) return <Problem>{problem}</Problem>;
  if (setup === undefined || answer.state === "asking") return null;
  if (answer.state === "failed") return <Problem>{answer.problem}</Problem>;
  const { rates } = answer.value;
  const says = !place
    ? "LiteLLM isn't set up, so this agent can't answer."
    : setup.key === "missing"
      ? "There is no key for this address yet, so this agent can't answer."
      : !models.includes(model)
        ? "This model isn't one of those you use, so this agent can't answer."
        : rates
          ? `${showDollars(rates.input)} reading and ${showDollars(rates.output)} writing per million tokens, the prices you entered. ${limitOn ? "Counted toward your limits." : "You have no spending limit on."}`
          : limitOn
            ? "It has no price, so this agent can't answer while a spending limit is on."
            : "It has no price, so Goober can't count what it costs.";
  return (
    <Section title={`How ${name} pays`}>
      <div className="card how-it-pays">
        <span className="about">
          <span className="about-name">
            {place ? `Through LiteLLM at ${place}` : "Through LiteLLM"}
          </span>
          <span className="note">{says}</span>
        </span>
        <ButtonLink href={placeOf.litellm}>
          {place ? "Open LiteLLM" : "Set up LiteLLM"}
        </ButtonLink>
      </div>
    </Section>
  );
}
