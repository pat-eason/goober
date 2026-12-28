// A second way out for an agent without a key: a plan of the user's that has the
// same models. One click changes who pays from now on, so it says so and can be
// undone. It is only offered when that plan can answer right away.

import { plainName } from "../identifiers/names.tsx";
import { type AgentEntry, updateAgent } from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import {
  BEHIND,
  PLANS,
  type PlanId,
  providerName,
  yourPlan,
} from "../settings/providers.ts";
import { GoesToPlan } from "./goes-to-plan.tsx";
import type { KnownModels } from "./model-names.ts";
import { useKnownModels } from "./offer.ts";
import { choosePlan, useFacts } from "./place-facts.ts";
import { type Facts, isUsedUp } from "./places.ts";

/**
 * The plan that can answer for somebody with this company and this model. One
 * that is in use and still looked for most likely can, so its button is there
 * from the beginning and nothing moves.
 */
export function planInstead(
  { provider, model }: Pick<AgentEntry, "provider" | "model">,
  facts: Facts,
  known: KnownModels | undefined,
): PlanId | undefined {
  const plan = PLANS.find((plan) => BEHIND[plan] === provider);
  if (plan === undefined) return undefined;
  const fact = facts[plan];
  const { is, chosen } = fact;
  if (is === "away" || is === "absent") return undefined;
  if (is === "looking" && !chosen) return undefined;
  if ("used_up" in fact && fact.used_up && isUsedUp(fact.used_up))
    return undefined;
  // The tool takes every model of its company by its full id. ChatGPT has only
  // the ones of its list.
  const isThere =
    plan === "claude_plan" || known?.[plan]?.some(({ id }) => id === model);
  return isThere ? plan : undefined;
}

/**
 * The two ways out for an agent without a key. With a plan that is in use already
 * it is one click against looking for a key, so that one comes first.
 */
export function KeyOrPlan({
  agent,
  href,
  label,
}: {
  agent: AgentEntry;
  /** To where a key is added. */
  href: string;
  label: string;
}) {
  const facts = useFacts({ look: agent.provider === BEHIND.claude_plan });
  const plan = planInstead(agent, facts, useKnownModels());
  const isInUse = plan !== undefined && facts[plan].chosen;
  const key = (
    <ButtonLink weight={isInUse ? "second" : "main"} href={href}>
      {label}
    </ButtonLink>
  );
  const instead = plan && (
    <PlanInstead agent={agent} plan={plan} facts={facts} />
  );
  return isInUse ? (
    <>
      {instead}
      {key}
    </>
  ) : (
    <>
      {key}
      {instead}
    </>
  );
}

/**
 * What to know before that one click, for the text beside the buttons. With a key
 * OpenAI had it already, and from then on it may also learn from it.
 */
export function InsteadNotice({ agent }: { agent: AgentEntry }) {
  const facts = useFacts({ look: false });
  const plan = planInstead(agent, facts, useKnownModels());
  const { id, name } = agent;
  return plan === "chatgpt" ? (
    <GoesToPlan
      who={{ names: [plainName(name)], ids: [id], provider: plan }}
      where="everywhere"
      wasSaid
    />
  ) : null;
}

const NEXT = ".buttons .button, textarea";

function PlanInstead({
  agent,
  plan,
  facts,
}: {
  agent: AgentEntry;
  plan: PlanId;
  facts: Facts;
}) {
  const { busy, problem, run } = useAction("Nothing was changed.");
  const { id, provider } = agent;
  const { is, chosen: wasChosen } = facts[plan];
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
        weight={wasChosen ? "main" : "second"}
        busy={busy || is === "looking"}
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
