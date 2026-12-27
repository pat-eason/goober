// A second way out for an agent without a key: a plan of the user's that has the
// same models. One click changes who pays from now on, so it says so and can be
// undone. It is only offered when that plan can answer right away.

import { plainName } from "../identifiers/names.tsx";
import { type AgentEntry, updateAgent } from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import {
  BEHIND,
  PLANS,
  type PlanId,
  providerName,
  yourPlan,
} from "../settings/providers.ts";
import type { KnownModels } from "./model-names.ts";
import { useKnownModels } from "./offer.ts";
import { choosePlan, useFacts } from "./place-facts.ts";
import type { Facts } from "./places.ts";

/** The plan that can answer for somebody with this company and this model. */
export function planInstead(
  { provider, model }: Pick<AgentEntry, "provider" | "model">,
  facts: Facts,
  known: KnownModels | undefined,
): PlanId | undefined {
  const plan = PLANS.find((plan) => BEHIND[plan] === provider);
  if (plan === undefined || facts[plan].is !== "ready") return undefined;
  // The tool takes every model of its company by its full id. ChatGPT has only
  // the ones of its list.
  const isThere =
    plan === "claude_plan" || known?.[plan]?.some(({ id }) => id === model);
  return isThere ? plan : undefined;
}

const NEXT = ".buttons .button, textarea";

export function PlanInstead({ agent }: { agent: AgentEntry }) {
  const facts = useFacts({ look: agent.provider === BEHIND.claude_plan });
  const plan = planInstead(agent, facts, useKnownModels());
  const { busy, problem, run } = useAction("Nothing was changed.");
  if (plan === undefined) return null;
  const { id, provider } = agent;
  const wasChosen = facts[plan].chosen;
  const change = async (around: Element | null) => {
    if (!wasChosen) await choosePlan(plan, true);
    await updateAgent({ id, provider: plan });
    // This button is gone by then. What comes next is in its place, or else the
    // field that the user writes in.
    requestAnimationFrame(() => {
      if (document.activeElement === document.body)
        around?.querySelector<HTMLElement>(NEXT)?.focus();
    });
    toast({
      text: `${plainName(agent.name)} answers with ${yourPlan(plan)} now, and not with a key for ${providerName(provider)}. The model is the same.`,
      async undo() {
        await updateAgent({ id, provider });
        if (!wasChosen) await choosePlan(plan, false);
      },
    });
  };
  return (
    <>
      <Button
        busy={busy}
        onClick={({ currentTarget }) => {
          const around = currentTarget.closest(".bar, .composer");
          void run(() => change(around));
        }}
      >
        Use {yourPlan(plan)} instead
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}
