// The models that an agent can have, in groups by the place that they come from,
// because that is also who pays. The names and prices come with the app: no
// provider is asked for them, since that would use the user's key without a click.

import { type Answer, useAnswer } from "../nav/data/answer.ts";
import { explainCode } from "../nav/data/problems.ts";
import {
  COMPANIES,
  companyOptions,
  isPlan,
  LITELLM,
  PLANS,
  PROVIDERS,
  type Provider,
  yourPlan,
} from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { useModels } from "./data.ts";
import { usualOf } from "./first-place.ts";
import {
  firstModels,
  type KnownModel,
  type KnownModels,
  modelName,
  type Source,
} from "./model-names.ts";
import { useChosenPlans, useFacts } from "./place-facts.ts";
import { countsWords, foundWords, planAway, upper } from "./place-words.ts";
import { type Facts, inUse, isSettled, PLACES } from "./places.ts";

/** What an agent answers with. */
export interface Chosen {
  provider: Provider;
  model: string;
  /** It is entered by its id, and not picked by its name. */
  other: boolean;
}

/** What Goober knows by name, and where agents can get it. */
export interface Offer {
  known: KnownModels;
  facts: Facts;
  /** Those that the user has chosen in their LiteLLM. */
  proxied: readonly string[];
}

async function readKnown(): Promise<KnownModels> {
  const list = async (provider: Source) =>
    (await call("models.list", { provider })).models;
  const lists = await Promise.all([
    // Without its list a plan still takes a model by its id.
    ...PLANS.map(async (plan) => [plan, await list(plan).catch(() => [])]),
    ...companyOptions.map(async ([company]) => [company, await list(company)]),
  ]);
  return Object.fromEntries(lists) as KnownModels;
}

/** Undefined until it is known. Everything can be shown without it. */
export function useKnownModels(): KnownModels | undefined {
  const { answer } = useAnswer(readKnown);
  return answer.state === "answered" ? answer.value : undefined;
}

export function useOffer(): Answer<Offer> {
  const { answer } = useAnswer(readKnown);
  // To look for that plan starts a program, so only for one that is in use.
  const facts = useFacts({ look: useChosenPlans().includes("claude_plan") });
  const proxied = useModels();
  if (answer.state !== "answered") return answer;
  if (!isSettled(facts)) return { state: "asking" };
  return { state: "answered", value: { known: answer.value, facts, proxied } };
}

export interface Group {
  provider: Provider;
  /** "Your Claude plan". */
  name: string;
  /** In a sentence: "Show all 16 from OpenAI". */
  source: string;
  pays?: string;
  models: readonly KnownModel[];
  /** Those that are shown at first. */
  first: readonly KnownModel[];
  /** Why no agent gets an answer there now. Then only what is chosen is shown. */
  closed?: string;
}

/** One that isn't in a list of ours, such as those of the user's LiteLLM. */
const unlisted = (id: string, name = id): KnownModel => ({
  id,
  name,
  usual: false,
  as_of: "",
  rates: null,
});

/** These were picked one by one, so there are more of them at first. */
const FEW_PROXIED = 8;

/** `isUsed` is whether the user has set this place up, or only uses it here. */
function groupOf(
  { known, facts, proxied }: Offer,
  provider: Provider,
): Group & { isUsed: boolean } {
  if (isPlan(provider)) {
    const models = known[provider] ?? [];
    const closed = planAway(facts, provider)?.text;
    return {
      provider,
      name: upper(yourPlan(provider)),
      source: yourPlan(provider),
      pays: countsWords(facts, provider),
      models,
      first: firstModels(models),
      isUsed: facts[provider].chosen,
      ...(closed !== undefined && { closed }),
    };
  }
  if (provider === LITELLM) {
    const { litellm } = facts;
    const name = PROVIDERS[LITELLM];
    const isThere = litellm.is === "ready";
    const models = proxied.map((id) => unlisted(id));
    return {
      provider,
      name: `Your ${name}`,
      source: `your ${name}`,
      pays: isThere
        ? `Through your proxy at ${litellm.address}.`
        : "Through your proxy.",
      models,
      first: models.slice(0, FEW_PROXIED),
      isUsed: litellm.chosen,
      ...(!isThere && {
        closed:
          litellm.is === "away" && litellm.why === "no_address"
            ? "It isn't set up now."
            : `${foundWords(facts).litellm?.text ?? "It can't be used now"}.`,
      }),
    };
  }
  const { keys } = facts;
  const hasKey = keys.is === "ready" && keys.companies.includes(provider);
  const models = known[provider] ?? [];
  const label = COMPANIES[provider];
  return {
    provider,
    name: `Your ${label} key`,
    source: label,
    pays: "You pay for what is used.",
    models,
    first: firstModels(models),
    isUsed: hasKey,
    ...(!hasKey && { closed: `There is no ${label} key yet.` }),
  };
}

const COMPANY_IDS = companyOptions.map(([id]) => id);

/**
 * One group for each place in use, and one for where `chosen` is from. As long
 * as there is no place, the companies show what there is to come.
 */
export function groupsOf(
  offer: Offer,
  chosen: Chosen,
): { groups: Group[]; isEmpty: boolean } {
  const providers = PLACES.flatMap((place): readonly Provider[] =>
    place === "keys" ? COMPANY_IDS : [place],
  );
  const all = providers.map((provider) => groupOf(offer, provider));
  const isEmpty = !all.some(({ isUsed }) => isUsed);
  const isHere = ({ provider }: Group) =>
    !chosen.other && chosen.provider === provider;
  const isCompany = ({ provider }: Group) => provider in COMPANIES;
  const groups = all
    .filter((it) => it.isUsed || isHere(it) || (isEmpty && isCompany(it)))
    .map(({ isUsed, ...group }): Group => {
      const id = isHere(group) ? chosen.model : "";
      const mine =
        group.models.find((model) => model.id === id) ??
        unlisted(id, modelName(offer.known, group.provider, id));
      const own = id === "" ? [] : [mine];
      if (isEmpty && isCompany(group)) {
        const { provider, source, models } = group;
        const usual = models.filter(({ usual }) => usual);
        return {
          provider,
          name: source,
          source,
          models,
          first: withOwn(usual, own),
        };
      }
      if (group.closed !== undefined)
        return { ...group, models: own, first: own };
      return {
        ...group,
        models: withOwn(group.models, own),
        first: withOwn(group.first, own),
      };
    });
  return { groups, isEmpty };
}

/** What is chosen is always there, also when it isn't listed any more. */
const withOwn = (rows: readonly KnownModel[], own: readonly KnownModel[]) => [
  ...rows,
  ...own.filter(({ id }) => rows.every((row) => row.id !== id)),
];

/** Where a model can be named by its id. A proxy only takes those chosen there. */
export function sourcesOf({ facts }: Offer): [Source, string][] {
  return [
    ...PLANS.filter((plan) => facts[plan].chosen).map(
      (plan): [Source, string] => [plan, upper(yourPlan(plan))],
    ),
    ...companyOptions,
  ];
}

/** What is chosen before the user has chosen anything. */
export function useUsual(offer: Answer<Offer>): Chosen | undefined {
  if (offer.state === "asking") return undefined;
  const other = { provider: "anthropic", model: "", other: true } as const;
  if (offer.state === "failed") return other;
  const { known, facts, proxied } = offer.value;
  // A plan that has to be signed in to again is still where the user wants to be.
  const place =
    usualOf(inUse(facts)) ?? PLANS.find((plan) => facts[plan].chosen);
  if (place === "litellm") {
    const [first = "", ...more] = proxied;
    // Goober knows nothing about these, so it doesn't say which one is right.
    return {
      provider: LITELLM,
      model: more.length === 0 ? first : "",
      other: false,
    };
  }
  const company = facts.keys.is === "ready" ? facts.keys.companies[0] : null;
  const provider =
    place === undefined || place === "keys" ? (company ?? "anthropic") : place;
  const usual = known[provider]?.find((model) => model.usual);
  return usual
    ? { provider, model: usual.id, other: false }
    : { ...other, provider };
}

/** What the app can say about it by itself. The engine has the last word. */
export function wrongModel(chosen: Chosen | undefined): string | undefined {
  if (chosen === undefined)
    return "Goober is still getting the list of models.";
  const id = chosen.model.trim();
  if (id !== "" && !/\s/.test(id)) return undefined;
  return chosen.other
    ? explainCode("model_invalid")
    : "Pick one of the models.";
}
