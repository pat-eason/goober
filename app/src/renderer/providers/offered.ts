// Whether the engine can answer with a plan at all. This is the one place that
// knows: a plan that the engine has no use for is no place where agents can get
// their models, so nothing in the app shows it or speaks of it.

import { useEffect } from "react";
import { create } from "zustand";
import { hasCode } from "../nav/data/problems.ts";
import type { PlanId } from "../settings/providers.ts";
import { call, useEngineStatus } from "../shell/engine.ts";
import { useClaudePlanFound } from "./claude-plan.ts";

const useChatGpt = create<{ isKnown?: boolean }>()(() => ({}));
/** Another engine can be there once the connection is back. */
let isAsked = false;

/** A refusal is there long before that. */
const AT_ONCE = 1_000;

/**
 * The engine lists models for each company and plan that it can ask. Before the
 * sign-in with ChatGPT that list is empty, and only a refusal says that there is
 * no such plan. Nobody asks OpenAI for this: the engine answers from what it knows.
 * No screen waits for one that takes its time.
 */
async function askForModels(): Promise<void> {
  if (isAsked) return;
  isAsked = true;
  const timer = setTimeout(() => {
    if (useChatGpt.getState().isKnown === undefined)
      useChatGpt.setState({ isKnown: true });
  }, AT_ONCE);
  const isKnown = await call("models.list", { provider: "chatgpt" }).then(
    () => true,
    (error) => !hasCode(error, "provider_unknown"),
  );
  clearTimeout(timer);
  useChatGpt.setState({ isKnown });
}

/**
 * Undefined until it is known, which is at once. For the plan that a tool has to
 * be asked about it is true until the engine says that it can't ask.
 */
export function useOffered(): Readonly<Record<PlanId, boolean | undefined>> {
  const isConnected = useEngineStatus().state === "connected";
  useEffect(() => {
    if (isConnected) void askForModels();
    else isAsked = false;
  }, [isConnected]);
  return {
    claude_plan: useClaudePlanFound() !== "absent",
    chatgpt: useChatGpt().isKnown,
  };
}
