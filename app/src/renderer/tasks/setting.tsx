// In the settings of a project: whether its agents suggest tasks. It is part of
// what each of them is told first, so a change makes all of them read again what
// they had read. What that costs is said before anybody changes it.

import type { Project, TasksSuggestPrice } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import { Asked } from "../nav/data/asked.ts";
import { setTasksSuggest } from "../nav/data/workspace.ts";
import { roundDollars } from "../settings/money.ts";
import { Toggle } from "../settings/parts/saved.tsx";
import { call } from "../shell/engine.ts";
import { SETTING } from "./words.ts";

const TOGETHER_MS = 300;

/** It grows with every reply, also while somebody looks at it. */
function usePrice(id: string): TasksSuggestPrice | undefined {
  const { watch, now } = useMemo(
    () =>
      new Asked(
        async () => (await call("project.tasks_suggest_price", { id })).value,
        (message) =>
          message.push === "event" &&
          /^(burst\.finished|agent\.|session\.|thread\.)/.test(message.kind),
        TOGETHER_MS,
      ),
    [id],
  );
  return useSyncExternalStore(watch, now);
}

function costOf(price: TasksSuggestPrice | undefined): string {
  if (price === undefined) return SETTING.looking;
  const { sessions, micro_usd, on_plan } = price;
  if (sessions === 0) return SETTING.nothing;
  if (micro_usd === null) return SETTING.unknown;
  const dollars = roundDollars(micro_usd);
  if (on_plan) return SETTING.onPlan(micro_usd > 0 ? dollars : undefined);
  return SETTING.about(dollars);
}

export function SuggestSetting({
  project: { id, tasks_suggest },
  disabled,
}: {
  project: Project;
  disabled: boolean;
}) {
  const price = usePrice(id);
  return (
    <Toggle
      name={SETTING.name}
      note={
        <>
          {SETTING.what} {!disabled && costOf(price)}
        </>
      }
      on={tasks_suggest}
      // Nobody changes it before they could have seen what that costs.
      disabled={disabled || price === undefined}
      save={(on) => setTasksSuggest(id, on)}
    />
  );
}
