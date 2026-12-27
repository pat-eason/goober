// Asks the engine beforehand what it would refuse an agent for, so that the user
// hears of it before writing a long message and not after. Nothing here asks a
// model anything, and whether there is a key is asked without reading it.

import { useCallback } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { useKeyChanges } from "../nav/data/keys.ts";
import type { AgentEntry } from "../nav/data/workspace.ts";
import { useLimitOn, useModels, usePriceChanges } from "../providers/data.ts";
import { useFacts } from "../providers/place-facts.ts";
import { planTrouble } from "../providers/place-words.ts";
import { isPlan, LITELLM } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import type { Trouble } from "./needs.ts";

type Model = readonly [provider: string, model: string];
const nameOf = (...model: Model) => model.join(" ");

/** What it can't tell is no trouble: the engine looks again before it sends. */
async function ofProvider(provider: string): Promise<Trouble | undefined> {
  if (provider !== LITELLM) {
    const { exists } = await call("secrets.exists", { provider });
    return exists ? undefined : "no_key";
  }
  const { place, key } = await call("litellm.get", {});
  if (place === null) return "no_address";
  return key === "missing" ? "no_key" : undefined;
}

async function hasPrice([provider, model]: Model): Promise<boolean> {
  return (await call("price.get", { provider, model })).rates !== null;
}

/** By the id of the agent. Empty until it is known. */
export function useTroubles(
  agents: readonly AgentEntry[],
): ReadonlyMap<string, Trouble> {
  const limitOn = useLimitOn() ?? false;
  const used = useModels();
  const prices = usePriceChanges();
  // A plan has neither a key nor a price.
  const paid = agents.filter(({ provider }) => !isPlan(provider));
  const facts = useFacts({
    look: agents.some(({ provider }) => provider === "claude_plan"),
  });
  const wanted = JSON.stringify(
    [...new Map(paid.map((it) => [nameOf(it.provider, it.model), it]))].map(
      ([, { provider, model }]) => [provider, model],
    ),
  );
  // biome-ignore lint/correctness/useExhaustiveDependencies: another price is another question.
  const ask = useCallback(async () => {
    const models = JSON.parse(wanted) as Model[];
    const providers = [...new Set(models.map(([provider]) => provider))];
    const [troubles, priced] = await Promise.all([
      Promise.all(providers.map((it) => ofProvider(it).catch(() => undefined))),
      Promise.all(
        models.map((it) => (limitOn ? hasPrice(it).catch(() => true) : true)),
      ),
    ]);
    return {
      providers: new Map(providers.map((it, at) => [it, troubles[at]])),
      priceless: new Set(
        models.filter((_, at) => !priced[at]).map((it) => nameOf(...it)),
      ),
    };
  }, [wanted, limitOn, prices]);
  const { answer, again } = useAnswer(ask);
  useKeyChanges(again);

  const found = new Map<string, Trouble>();
  for (const { id, provider } of agents) {
    const trouble = isPlan(provider) && planTrouble(facts, provider);
    if (trouble) found.set(id, trouble);
  }
  if (answer.state !== "answered") return found;
  const { providers, priceless } = answer.value;
  for (const { id, provider, model } of paid) {
    const trouble =
      providers.get(provider) ??
      (provider === LITELLM && !used.includes(model)
        ? "model_not_chosen"
        : priceless.has(nameOf(provider, model))
          ? "price_unknown"
          : undefined);
    if (trouble) found.set(id, trouble);
  }
  return found;
}
