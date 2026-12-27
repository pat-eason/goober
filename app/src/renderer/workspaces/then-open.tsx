// What opens in a new project once it is there. A coding tool starts only by the
// button of the form, so it is named right above that.

import type { CodingRun } from "@goober/protocol";
import { useId } from "react";
import { useAll } from "../nav/data/workspace.ts";
import { type Looks, useTools } from "../tools/found.ts";
import {
  isRunnable,
  RUNNABLE,
  type Runnable,
  TOOL_NAMES,
} from "../tools/names.ts";
import { useUsualTool } from "../tools/usual.ts";
import { useRuns } from "../workarea/data/runs.ts";
import type { Work } from "./when-ready.ts";

/** `talk` is the conversation with the user's agents, and starts nothing. */
export type Then = Work | "talk";

/** Those that this Mac has, or that nobody has looked for yet. */
export const installed = (looks: Looks): Runnable[] =>
  RUNNABLE.filter((tool) => looks[tool].found?.is !== "missing");

/** The one that was started last, wherever that was. */
function lastTool(runs: Iterable<CodingRun>): Runnable | undefined {
  let last: CodingRun | undefined;
  for (const run of runs)
    if (isRunnable(run.tool) && (!last || run.created_at > last.created_at))
      last = run;
  return last && isRunnable(last.tool) ? last.tool : undefined;
}

/** What can be chosen, and what is chosen while the user has said nothing. */
export function useThen(before: Then | undefined): {
  offered: readonly Then[];
  usual: Then;
} {
  const tools = installed(useTools());
  const agents = [...useAll("agents").values()].some((it) => !it.archived);
  const preferred = useUsualTool(undefined);
  const offered: readonly Then[] = [...tools, "terminal", "talk"];
  const last = lastTool(useRuns().values()) ?? preferred;
  const usual =
    [before, last, ...tools].find(
      (each) => each !== undefined && offered.includes(each),
    ) ?? (agents ? "talk" : "terminal");
  return { offered, usual };
}

const nameOf = (then: Then): string =>
  then === "terminal"
    ? "Terminal"
    : then === "talk"
      ? "Your agents"
      : TOOL_NAMES[then];

export function ThenOpen({
  value,
  offered,
  onChoose,
}: {
  value: Then;
  offered: readonly Then[];
  onChoose: (then: Then) => void;
}) {
  const name = useId();
  return (
    <fieldset className="plain then-open">
      <legend className="label">Then open</legend>
      <div className="modes">
        {offered.map((then) => (
          <label key={then}>
            <input
              type="radio"
              name={name}
              checked={value === then}
              onChange={() => onChoose(then)}
            />
            {nameOf(then)}
          </label>
        ))}
      </div>
    </fieldset>
  );
}
