import type { LiteLlmModels } from "@goober/protocol";
import { useState } from "react";
import { explain, hasCode } from "../nav/data/problems.ts";
import { useLimits } from "../nav/data/workspace.ts";
import { chooseLimits, limitsChosen } from "../settings/limits-first.ts";
import { useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";

/** Asks LiteLLM for its models. It is free, and shows whether the key works. */
export function useAsking(answered: (found: LiteLlmModels) => void) {
  const limits = useLimits();
  const [problem, setProblem] = useState<string>();
  const { busy, run } = useAction();
  const ask = () => {
    // Nothing at all is sent before that, whatever it costs.
    if (!limitsChosen(limits, ["dollars"])) return;
    setProblem(undefined);
    void run(async () => {
      try {
        answered(await call("litellm.list_models", {}));
      } catch (error) {
        if (hasCode(error, "limits_not_set")) chooseLimits();
        else setProblem(explain(error));
      }
    });
  };
  return { busy, problem, ask };
}
