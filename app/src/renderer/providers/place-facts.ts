// Asks what is known about each place where agents can get their models.

import type { LiteLlmSetup, SignInState } from "@goober/protocol";
import { useCallback } from "react";
import { useSignIn } from "../chatgpt/state.ts";
import { useAnswer } from "../nav/data/answer.ts";
import { useKeyChanges } from "../nav/data/keys.ts";
import { changeSetting, useSetting } from "../nav/data/workspace.ts";
import {
  type Company,
  companyOptions,
  PLANS,
  type PlanId,
} from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { useClaudePlan, useClaudePlanNow } from "./claude-plan.ts";
import { short, useModels } from "./data.ts";
import { useOffered } from "./offered.ts";
import { claudeFact, type Facts } from "./places.ts";

/**
 * A key or a proxy is chosen by setting it up. The sign-in of a coding tool was
 * there before Goober, so to use that plan is a setting that begins as off. The
 * one with ChatGPT was made for Goober, so its setting begins as on.
 */
export const SWITCHES = {
  claude_plan: "providers.claude_plan.enabled",
  chatgpt: "providers.chatgpt.enabled",
} as const satisfies Record<PlanId, string>;

/** Those that the user has chosen, whether or not they are there now. */
export function useChosenPlans(): PlanId[] {
  const claude = useSetting(SWITCHES.claude_plan) ?? false;
  const isOn = useSetting(SWITCHES.chatgpt) ?? false;
  const signIn = useSignIn(true);
  const offered = useOffered();
  const chosen = {
    claude_plan: claude,
    chatgpt: chatGptFact(signIn, isOn, offered.chatgpt).chosen,
  };
  return PLANS.filter((plan) => offered[plan] && chosen[plan]);
}

/**
 * Only after a click on it. Agents that have its models can answer then. Each has
 * a method of its own, and no other way changes these, so that no agent does.
 */
export const choosePlan = (plan: PlanId, enabled: boolean): Promise<void> =>
  changeSetting(SWITCHES[plan], enabled, () =>
    call(`${plan}.set_enabled`, { enabled }),
  );

/**
 * Whether agents can use this plan again, for a line that says they couldn't. It
 * looks for as long as it is given one.
 */
export function usePlanIsBack(plan: PlanId | undefined): boolean {
  const claude = useSetting(SWITCHES.claude_plan) ?? false;
  const chatgpt = useSetting(SWITCHES.chatgpt) ?? false;
  const found = useClaudePlanNow(plan === "claude_plan");
  const signIn = useSignIn(plan === "chatgpt");
  const offered = useOffered();
  if (plan === undefined) return false;
  const { is, chosen } =
    plan === "claude_plan"
      ? claudeFact(found, claude)
      : chatGptFact(signIn, chatgpt, offered.chatgpt);
  return is === "ready" && chosen;
}

async function hasKey(provider: Company): Promise<boolean> {
  try {
    return (await call("secrets.exists", { provider })).exists;
  } catch {
    // The Keychain is locked. The page of the keys says so.
    return false;
  }
}

/** Whether there is a key is asked without reading it. */
async function askForKeys(): Promise<{
  companies: Company[];
  litellm: LiteLlmSetup | undefined;
}> {
  const [litellm, ...has] = await Promise.all([
    call("litellm.get", {}).catch(() => undefined),
    ...companyOptions.map(([provider]) => hasKey(provider)),
  ]);
  return {
    litellm,
    companies: companyOptions.flatMap(([provider], at) =>
      has[at] ? [provider] : [],
    ),
  };
}

/** Whoever isn't signed in has chosen nothing, whatever the setting is. */
export function chatGptFact(
  state: SignInState | "failed" | undefined,
  isOn: boolean,
  isOffered: boolean | undefined,
): Facts["chatgpt"] {
  if (isOffered === false) return { is: "absent", chosen: false };
  if (state === undefined || isOffered === undefined)
    return { is: "looking", chosen: false };
  if (state === "failed") return { is: "away", why: "unclear", chosen: isOn };
  const { phase, account, again } = state;
  // Waiting is a second sign-in, or the first. Who is signed in is said after it.
  if (phase === "signed_in") return { is: "ready", account, chosen: isOn };
  if (again)
    return { is: "away", why: "again", text: again.text, chosen: isOn };
  return { is: "away", why: "signed_out", chosen: false };
}

function liteLlmFact(
  setup: LiteLlmSetup | undefined,
  models: number,
): Facts["litellm"] {
  const address = setup?.place && short(setup.place.address);
  if (!setup || !address)
    return { is: "away", why: "no_address", chosen: false };
  if (setup.key === "missing")
    return { is: "away", why: "no_key", address, chosen: true };
  return models === 0
    ? { is: "away", why: "no_models", address, chosen: true }
    : { is: "ready", address, models, chosen: true };
}

/**
 * Whether the user has chosen no other place beside this plan. One that can't be
 * used now counts as well: the list of models says why, and what to do about it.
 * Without a plan nothing is asked.
 */
export function useIsOnlyPlace(plan: PlanId | undefined): boolean {
  const chosen = useChosenPlans();
  const models = useModels().length;
  const isAsked = plan !== undefined;
  const ask = useCallback(
    async () => (isAsked ? askForKeys() : undefined),
    [isAsked],
  );
  const { answer, again } = useAnswer(ask);
  useKeyChanges(again);
  const known = answer.state === "answered" ? answer.value : undefined;
  return (
    known !== undefined &&
    known.companies.length === 0 &&
    !liteLlmFact(known.litellm, models).chosen &&
    chosen.every((id) => id === plan)
  );
}

/**
 * What is known by now. To look for a plan can start a program, so only the
 * screens that show what was found `look`. Everybody else goes by what they have
 * found, and by what the user has chosen.
 */
export function useFacts({ look }: { look: boolean }): Facts {
  const claude = useSetting(SWITCHES.claude_plan) ?? false;
  const chatgpt = useSetting(SWITCHES.chatgpt) ?? false;
  const plan = useClaudePlan(look);
  // The engine knows these by itself.
  const signIn = useSignIn(true);
  const offered = useOffered();
  const models = useModels().length;
  const ask = useCallback(askForKeys, []);
  const { answer, again } = useAnswer(ask);
  useKeyChanges(again);
  const known = answer.state === "answered" ? answer.value : undefined;
  const looking = { is: "looking", chosen: false } as const;
  return {
    claude_plan: claudeFact(plan, claude),
    chatgpt: chatGptFact(signIn, chatgpt, offered.chatgpt),
    keys:
      known === undefined
        ? looking
        : known.companies.length === 0
          ? { is: "away", why: "no_key", chosen: false }
          : { is: "ready", companies: known.companies, chosen: true },
    litellm: known === undefined ? looking : liteLlmFact(known.litellm, models),
  };
}
