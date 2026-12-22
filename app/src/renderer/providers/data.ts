// What the app knows of the user's LiteLLM. Where it is and which models are used
// are settings, so they are in the mirror. Whether there is a key is asked while
// a screen shows it: see settings/keys.tsx.

import type {
  LiteLlmAddress,
  LiteLlmSetup,
  ModelPrice,
} from "@goober/protocol";
import { useCallback, useEffect, useRef, useState } from "react";
import { keysChanged } from "../nav/data/keys.ts";
import { explain, explainCode } from "../nav/data/problems.ts";
import { listen, useLimits, useSetting } from "../nav/data/workspace.ts";
import {
  LITELLM,
  PROVIDERS,
  type Provider,
  providerName,
} from "../settings/providers.ts";
import { call, useEngineStatus } from "../shell/engine.ts";

/** `localhost:4000`. The engine has written it in its one spelling. */
const short = (address: string): string => address.replace(/^https?:\/\//, "");

/** Where it is, for a sentence. Undefined when there is none. */
export const usePlace = (): string | undefined => {
  const address = useSetting("litellm.address");
  return address ? short(address) : undefined;
};

/** What is said in other words when it is about the user's own LiteLLM. */
const TROUBLE: Partial<Record<string, string>> = {
  auth: "LiteLLM refused this key. Replace it, or look at the key in LiteLLM.",
  billing:
    "LiteLLM says that a budget is used up. Look at the budget of this key there.",
  model_not_found: "LiteLLM doesn't know this model, or the key can't use it.",
  provider_failed:
    "LiteLLM couldn't get an answer, or something went wrong in it. Its own log says more.",
  redirected:
    "The address of your LiteLLM led somewhere else, and Goober doesn't follow.",
  unreachable: "Goober couldn't reach your LiteLLM. Is it running?",
  bad_response:
    "What answered didn't sound like LiteLLM. Is something else running at this address?",
};

export const explainLiteLlm = (code: string): string =>
  TROUBLE[code] ?? explainCode(code);

const NONE: readonly string[] = [];

/** The models of it that agents may use. */
export const useModels = (): readonly string[] =>
  useSetting("litellm.models") ?? NONE;

/** "LiteLLM at localhost:4000", and the plain name of everybody else. */
export const nameWithPlace = (
  provider: string,
  place: string | undefined,
): string =>
  provider === LITELLM && place
    ? `${PROVIDERS[LITELLM]} at ${place}`
    : providerName(provider);

/** Where the model of an agent can come from, with the address of the proxy. */
export function useProviderOptions(): [Provider, string][] {
  const place = usePlace();
  return Object.entries(PROVIDERS).map(([id, name]) => [
    id as Provider,
    id === LITELLM && place ? `${name}, at ${place}` : name,
  ]);
}

/** Whether a model without a price can be used. Undefined until it is known. */
export function useLimitOn(): boolean | undefined {
  const limits = useLimits();
  return limits && [limits.burst_ask, limits.daily_stop].some(isAmount);
}
const isAmount = (limit: unknown) => limit !== null && limit !== "off";

/**
 * The address and whether there is a key for it. What was there stays until the
 * engine has said something new, so that nothing jumps. `put` takes in what a
 * change has answered.
 */
export function useSetup() {
  const address = useSetting("litellm.address");
  const auth = useSetting("litellm.auth");
  const connected = useEngineStatus().state === "connected";
  const [setup, setSetup] = useState<LiteLlmSetup>();
  const [problem, setProblem] = useState<string>();
  const round = useRef(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: each change is another question.
  useEffect(() => {
    if (!connected) return;
    round.current += 1;
    const mine = round.current;
    call("litellm.get", {}).then(
      (found) => {
        if (mine !== round.current) return;
        setSetup(found);
        setProblem(undefined);
      },
      (error) => {
        if (mine === round.current) setProblem(explain(error));
      },
    );
    return () => {
      round.current += 1;
    };
  }, [connected, address, auth]);
  const put = useCallback((changed: LiteLlmSetup) => {
    round.current += 1;
    setSetup(changed);
    setProblem(undefined);
    keysChanged();
  }, []);
  return { setup, problem, put };
}

/** What the engine says about an address that somebody is typing. */
export type Checked = { typed: string } & (
  | { place: LiteLlmAddress; problem?: undefined }
  | { place?: undefined; problem: string }
);

/** How long after the last key. Half an address is no mistake yet. */
const PAUSE = 300;

/**
 * Undefined while nobody has said anything about exactly this text. The rules are
 * the engine's, and the app has none of its own.
 */
export function useChecked(typed: string | undefined): Checked | undefined {
  const [checked, setChecked] = useState<Checked>();
  useEffect(() => {
    if (typed === undefined || typed.trim() === "") return;
    let wanted = true;
    const ask = async () => {
      let next: Checked;
      try {
        const place = await call("litellm.check", { address: typed });
        next = { typed, place };
      } catch (error) {
        next = { typed, problem: explain(error) };
      }
      if (wanted) setChecked(next);
    };
    const timer = setTimeout(() => void ask(), PAUSE);
    return () => {
      wanted = false;
      clearTimeout(timer);
    };
  }, [typed]);
  return checked?.typed === typed ? checked : undefined;
}

/**
 * Counts the changes of any price, also those from another window. An event
 * doesn't say which price it is about.
 */
export function usePriceChanges(): number {
  const [changes, setChanges] = useState(0);
  useEffect(
    () =>
      listen((message) => {
        if (message.push === "event" && message.entity_type === "model_price")
          setChanges((before) => before + 1);
      }),
    [],
  );
  return changes;
}

/** Prices asked for at once. The rest of the app has questions too. */
const AT_ONCE = 4;

/** What these models cost, as far as it is known by now. */
export function usePrices(models: readonly string[]) {
  const [prices, setPrices] = useState<ReadonlyMap<string, ModelPrice>>(
    new Map(),
  );
  const asked = useRef(new Set<string>());
  const changes = usePriceChanges();
  const before = useRef(changes);
  const put = useCallback(
    (price: ModelPrice) =>
      setPrices((now) => new Map(now).set(price.model, price)),
    [],
  );
  // No id of a model has a space in it.
  const wanted = models.join(" ");
  useEffect(() => {
    // All of them again. What was known stays on the screen until then.
    if (before.current !== changes) asked.current.clear();
    before.current = changes;
    const due = wanted
      .split(" ")
      .filter((model) => model !== "" && !asked.current.has(model));
    for (const model of due) asked.current.add(model);
    const work = async () => {
      for (let model = due.shift(); model !== undefined; model = due.shift())
        try {
          put(await call("price.get", { provider: LITELLM, model }));
        } catch {
          // It shows as not known, and is asked for with the next change.
          asked.current.delete(model);
        }
    };
    for (let at = 0; at < AT_ONCE; at++) void work();
  }, [wanted, changes, put]);
  return { prices, put };
}
