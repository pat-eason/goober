// In the settings of a project: whether its agents suggest tasks, and whether they
// ask for decisions. Each is part of what all of them are told first, so a change
// makes them read again what they had read. What that costs is said before anybody
// changes it.

import type { Project, TasksSuggestPrice } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import { DECISIONS } from "../decisions/words.ts";
import { Asked } from "../nav/data/asked.ts";
import { setDecisionsSuggest, setTasksSuggest } from "../nav/data/workspace.ts";
import { roundDollars } from "../settings/money.ts";
import { Toggle } from "../settings/parts/saved.tsx";
import { call } from "../shell/engine.ts";
import { SETTING } from "./words.ts";

const TOGETHER_MS = 300;

type Price = "project.tasks_suggest_price" | "project.decisions_suggest_price";

/** It grows with every reply, also while somebody looks at it. */
function usePrice(id: string, price: Price): TasksSuggestPrice | undefined {
  const { watch, now } = useMemo(
    () =>
      new Asked(
        async () => (await call(price, { id })).value,
        (message) =>
          message.push === "event" &&
          /^(burst\.finished|agent\.|session\.|thread\.)/.test(message.kind),
        TOGETHER_MS,
      ),
    [id, price],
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

interface SettingProps {
  project: Project;
  disabled: boolean;
}

export const SuggestSetting = ({ project, disabled }: SettingProps) => (
  <Told
    name={SETTING.name}
    what={SETTING.what}
    on={project.tasks_suggest}
    price={usePrice(project.id, "project.tasks_suggest_price")}
    disabled={disabled}
    save={(on) => setTasksSuggest(project.id, on)}
  />
);

export const DecisionsSetting = ({ project, disabled }: SettingProps) => (
  <Told
    name={DECISIONS.setting}
    what={DECISIONS.what}
    on={project.decisions_suggest}
    price={usePrice(project.id, "project.decisions_suggest_price")}
    disabled={disabled}
    save={(on) => setDecisionsSuggest(project.id, on)}
  />
);

function Told({
  name,
  what,
  on,
  price,
  disabled,
  save,
}: {
  name: string;
  what: string;
  on: boolean;
  price: TasksSuggestPrice | undefined;
  disabled: boolean;
  save: (on: boolean) => Promise<void>;
}) {
  return (
    <Toggle
      name={name}
      note={
        <>
          {what} {!disabled && costOf(price)}
        </>
      }
      on={on}
      // Nobody changes it before they could have seen what that costs.
      disabled={disabled || price === undefined}
      save={save}
    />
  );
}
