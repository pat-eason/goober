// The models that an agent can have, in groups by the place that they come from,
// because that is also who pays. The names and prices come with the app: no
// provider is asked for them, since that would use the user's key without a click.
// Only OpenAI says itself which ones there are on a ChatGPT plan. It is asked when
// the user opens the list, and by nothing else here.

import type { ModelList } from "@goober/protocol";
import { useCallback, useEffect, useRef, useState } from "react";
import { useSignIn } from "../chatgpt/state.ts";
import { type Answer, useAnswer } from "../nav/data/answer.ts";
import { areChosen } from "../nav/data/limits.ts";
import { explainCode } from "../nav/data/problems.ts";
import { useLimits } from "../nav/data/workspace.ts";
import {
  COMPANIES,
  companyOptions,
  isPlan,
  LITELLM,
  PLANS,
  type PlanId,
  PROVIDERS,
  type Provider,
  yourPlan,
} from "../settings/providers.ts";
import { call, useEngineStatus } from "../shell/engine.ts";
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
import {
  COMING,
  countsWords,
  foundWords,
  planAway,
  type Unlisted,
  unlistedWords,
  upper,
} from "./place-words.ts";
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
  /** Why the list of a plan is empty, as a code. */
  missing?: Lists["missing"];
  /** OpenAI is asked for its list for the first time. That can take a while. */
  isComing?: boolean;
  /** Asks OpenAI once more. */
  again?: () => void;
  /** Until that is answered. */
  isLooking?: boolean;
}

interface Lists {
  known: KnownModels;
  missing: Readonly<Partial<Record<PlanId, string>>>;
}

/** Without its list a plan still takes a model by its id. */
const NO_LIST: ModelList = { models: [] };

/** What Goober knows by itself. No company hears of this. */
async function readLists(): Promise<Lists> {
  const list = (provider: Source): Promise<ModelList> =>
    call("models.list", { provider });
  const lists = await Promise.all([
    ...PLANS.map(
      async (plan) => [plan, await list(plan).catch(() => NO_LIST)] as const,
    ),
    ...companyOptions.map(
      async ([company]) => [company, await list(company)] as const,
    ),
  ]);
  return {
    known: Object.fromEntries(lists.map(([id, { models }]) => [id, models])),
    missing: Object.fromEntries(
      lists.flatMap(([id, { missing }]) => (missing ? [[id, missing]] : [])),
    ),
  };
}

/**
 * The list of ChatGPT's models comes with a sign-in, and nobody is asked for it
 * before the limits are chosen. So after either of them there can be another one.
 */
function useLists() {
  const asked = useAnswer(readLists);
  const { again } = asked;
  const signIn = useSignIn(false);
  const phase = typeof signIn === "object" ? signIn.phase : signIn;
  const hasLimits = areChosen(useLimits(), ["requests"]);
  const now = `${phase} ${hasLimits}`;
  const then = useRef(now);
  useEffect(() => {
    if (then.current === now) return;
    then.current = now;
    again();
  }, [now, again]);
  return asked;
}

interface Theirs {
  /** What they said last, since the user has opened the list. */
  list: ModelList | undefined;
  isAsked: boolean;
  again: () => void;
}

/**
 * OpenAI's own list. It is asked with the user's sign-in, so only once each time
 * that the user opens the list, and when they look again. A new connection to the
 * engine is no reason: `useAnswer` would ask then.
 */
function useTheirs(isOpen: boolean): Theirs {
  const connected = useEngineStatus().state === "connected";
  /** How often the user has wanted it. */
  const [wanted, setWanted] = useState(1);
  const [said, setSaid] = useState<{ to: number; list: ModelList }>();
  const asked = useRef(0);
  useEffect(() => {
    if (isOpen) return;
    asked.current = 0;
    setSaid(undefined);
  }, [isOpen]);
  useEffect(() => {
    if (!isOpen || !connected || asked.current === wanted) return;
    asked.current = wanted;
    void call("models.list", { provider: "chatgpt", ask: true })
      .catch(() => NO_LIST)
      .then((list) => {
        if (asked.current === wanted) setSaid({ to: wanted, list });
      });
  }, [isOpen, connected, wanted]);
  const again = useCallback(() => setWanted((count) => count + 1), []);
  return { list: said?.list, isAsked: isOpen && said?.to !== wanted, again };
}

/** Undefined until it is known. Everything can be shown without it. */
export function useKnownModels(): KnownModels | undefined {
  const { answer } = useLists();
  return answer.state === "answered" ? answer.value.known : undefined;
}

/** `isOpen` is whether the user looks at the list, and not only at one model. */
export function useOffer(isOpen: boolean): Answer<Offer> {
  const { answer, again } = useLists();
  // To look for that plan starts a program, so only for one that is in use.
  const facts = useFacts({ look: useChosenPlans().includes("claude_plan") });
  const hasLimits = areChosen(useLimits(), ["requests"]);
  // Nobody has to be asked for a list that no agent could use now.
  const isReady = facts.chatgpt.is === "ready" && facts.chatgpt.chosen;
  const theirs = useTheirs(isOpen && isReady && hasLimits);
  // The names stay once the list is closed.
  const { list } = theirs;
  useEffect(() => {
    if (list) again();
  }, [list, again]);
  const proxied = useModels();
  if (answer.state !== "answered") return answer;
  if (!isSettled(facts)) return { state: "asking" };
  const { known, missing } = answer.value;
  const chatgpt = list?.models ?? known.chatgpt ?? [];
  const why = list ? list.missing : missing.chatgpt;
  return {
    state: "answered",
    value: {
      known: { ...known, chatgpt },
      missing: why === undefined ? {} : { chatgpt: why },
      facts,
      proxied,
      isComing: theirs.isAsked && !list && chatgpt.length === 0,
      again: theirs.again,
      isLooking: theirs.isAsked && list !== undefined,
    },
  };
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
  /** Agents get answers there, and the list of its models isn't there. */
  unlisted?: Unlisted;
}

/** One that isn't in a list of ours, such as those of the user's LiteLLM. */
const byId = (id: string, name = id): KnownModel => ({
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
  { known, facts, proxied, missing, isComing }: Offer,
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
      ...(closed !== undefined
        ? { closed }
        : models.length === 0 && {
            unlisted:
              isComing && provider === "chatgpt"
                ? COMING
                : unlistedWords(missing?.[provider]),
          }),
    };
  }
  if (provider === LITELLM) {
    const { litellm } = facts;
    const name = PROVIDERS[LITELLM];
    const isThere = litellm.is === "ready";
    const models = proxied.map((id) => byId(id));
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
        byId(id, modelName(offer.known, group.provider, id));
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

const SHUT = ["chatgpt_not_eligible", "chatgpt_not_allowed"];

/** What is chosen before the user has chosen anything. */
export function useUsual(offer: Answer<Offer>): Chosen | undefined {
  if (offer.state === "asking") return undefined;
  const other = { provider: "anthropic", model: "", other: true } as const;
  if (offer.state === "failed") return other;
  const { known, facts, proxied, missing } = offer.value;
  // No model there would answer for this account, whatever its id is.
  const isShut = SHUT.includes(missing?.chatgpt ?? "");
  // A plan that has to be signed in to again is still where the user wants to be.
  const place =
    usualOf(inUse(facts).filter((id) => !(isShut && id === "chatgpt"))) ??
    PLANS.find((plan) => facts[plan].chosen);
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
  const models = known[provider];
  // OpenAI says of none on a plan that it is the usual one. Theirs is in order.
  const usual =
    models?.find((model) => model.usual) ??
    (isPlan(provider) ? models?.[0] : undefined);
  // It is the first one then, unless the user has chosen another by that time.
  if (!usual && provider === "chatgpt" && offer.value.isComing)
    return { provider, model: "", other: false };
  return usual
    ? { provider, model: usual.id, other: false }
    : { ...other, provider };
}

/** What the app can say about it by itself. The engine has the last word. */
export function wrongModel(
  chosen: Chosen | undefined,
  offer?: Answer<Offer>,
): string | undefined {
  const isComing =
    chosen?.provider === "chatgpt" &&
    offer?.state === "answered" &&
    offer.value.isComing === true;
  const id = chosen?.model.trim() ?? "";
  if (chosen === undefined || (isComing && id === "" && !chosen.other))
    return "Goober is still getting the list of models.";
  if (id !== "" && !/\s/.test(id)) return undefined;
  return chosen.other
    ? explainCode("model_invalid")
    : "Pick one of the models.";
}
