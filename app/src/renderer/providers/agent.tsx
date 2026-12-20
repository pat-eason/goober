// What is different about an agent whose model comes from LiteLLM: which models
// there are to pick from, and where its text goes and what that costs.

import { type ReactNode, useCallback, useEffect } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { placeOf } from "../nav/places.ts";
import { showDollars } from "../settings/money.ts";
import {
  ButtonLink,
  Choice,
  Problem,
  Section,
} from "../settings/parts/parts.tsx";
import { SavedChoice } from "../settings/parts/saved.tsx";
import { LITELLM } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import {
  useLimitOn,
  useModels,
  usePlace,
  usePriceChanges,
  useSetup,
} from "./data.ts";

const LABEL = "Model";

const NO_MODELS = (
  <>
    You haven't chosen any yet. <a href={placeOf.litellm}>Open LiteLLM</a> to do
    that.
  </>
);

/** The chosen ones, and the one an agent has also when it is none of them. */
function useOptions(now: string): [string, string][] {
  const models = useModels();
  const options = models.map((model): [string, string] => [model, model]);
  if (now === "") options.unshift(["", "Pick a model"]);
  else if (!models.includes(now))
    options.unshift([now, `${now}, which you don't use any more`]);
  return options;
}

/** For an agent that is being made. */
export function PickModel({
  value,
  onChoose,
  problem,
}: {
  value: string;
  onChoose: (model: string) => void;
  problem?: string | undefined;
}) {
  const options = useOptions(value);
  const none = useModels().length === 0;
  return (
    <Choice
      label={LABEL}
      value={value}
      options={options}
      onChoose={onChoose}
      problem={problem}
      {...(none && { note: NO_MODELS })}
    />
  );
}

/** For one that is there. */
export function SavedModel({
  value,
  note,
  save,
}: {
  value: string;
  note?: ReactNode;
  save: (model: string) => Promise<unknown>;
}) {
  const options = useOptions(value);
  const none = useModels().length === 0;
  const below = none ? NO_MODELS : note;
  return (
    <SavedChoice
      label={LABEL}
      value={value}
      options={options}
      save={async (model) => {
        if (model !== "") await save(model);
      }}
      {...(below !== undefined && { note: below })}
    />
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
