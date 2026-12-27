// Which coding tool a session is handed off to. The one that was used last in this
// project comes first, and none of them is better than another.

import { type CodingRun, type Project, SETTINGS } from "@goober/protocol";
import { useSetting } from "../nav/data/workspace.ts";
import { type Look, useLooks, useTools } from "../tools/found.ts";
import { isRunnable, RUNNABLE, type Runnable } from "../tools/names.ts";
import { useRuns } from "../workarea/data/runs.ts";

type Looks = Readonly<Record<Runnable, Pick<Look, "found">>>;

export interface ToolChoice {
  /** The one that a preview is asked for. */
  tool: Runnable;
  /** What there is to choose from. With one there is no choice to make. */
  offered: readonly Runnable[];
  /** Another one than `tool` that Goober can start. */
  other: Runnable | undefined;
  /**
   * Goober has looked for all of them, and there is none. One that is too old, or
   * that gave no answer, is there.
   */
  isNone: boolean;
  /**
   * There is a reason for `tool`: it is on this Mac, it has built here, or
   * somebody has chosen it. Without one it is only the first of a list.
   */
  isMeant: boolean;
}

/** The one that built in this project last. */
export function lastTool(
  runs: Iterable<Pick<CodingRun, "project_id" | "tool" | "created_at">>,
  project: string,
): Runnable | undefined {
  let last: Runnable | undefined;
  let at = 0;
  for (const { project_id, tool, created_at } of runs)
    if (project_id === project && isRunnable(tool) && created_at > at)
      [last, at] = [tool, created_at];
  return last;
}

/** What the settings have when nobody has touched them. */
const { default: UNTOUCHED } = SETTINGS["tools.build_with"];

export function chooseTool(
  looks: Looks,
  /** From the best reason to the last one, which is that of the settings. */
  usual: readonly (string | null | undefined)[],
  /** What the user has chosen on this page. */
  chosen: string | undefined,
): ToolChoice {
  const isReady = (tool: Runnable) => looks[tool].found?.is === "ready";
  const isKnown = (tool: Runnable) => looks[tool].found !== undefined;
  const first = usual.find((it) => it != null && isRunnable(it));
  const isUntouched =
    usual.at(-1) === UNTOUCHED &&
    !usual.slice(0, -1).some((it) => it != null && isRunnable(it));
  const inOrder = [...RUNNABLE].sort(
    (a, b) => Number(b === first) - Number(a === first),
  );
  const offered = inOrder.filter(isReady);
  const [best = RUNNABLE[0]] = inOrder;
  const isGone = isKnown(best) && !isReady(best);
  // What the user has chosen stays, and the page says why it can't be started.
  const tool =
    chosen !== undefined && isRunnable(chosen)
      ? chosen
      : ((isGone ? offered[0] : undefined) ?? best);
  return {
    tool,
    offered,
    other: offered.find((it) => it !== tool),
    isNone: RUNNABLE.every((it) => looks[it].found?.is === "missing"),
    isMeant: tool === chosen || isReady(tool) || !isUntouched,
  };
}

function useUsual({ id, coding_tool }: Project) {
  const runs = useRuns();
  const usual = useSetting("tools.build_with");
  return [lastTool(runs.values(), id), coding_tool, usual];
}

/** For the page. It looks for the tools, which starts each of them once. */
export const useToolChoice = (
  project: Project,
  chosen: string | undefined,
): ToolChoice => chooseTool(useTools(), useUsual(project), chosen);

/**
 * For the ways there, which many screens have. They go by what is known already,
 * because looking for a tool starts the user's shell and the tool. So there can be
 * no tool to name.
 */
export function useKnownTools(project: Project): {
  tool: Runnable | undefined;
  other: Runnable | undefined;
} {
  const it = chooseTool(useLooks(), useUsual(project), undefined);
  const isNamed = it.isMeant && !it.isNone;
  return { tool: isNamed ? it.tool : undefined, other: it.other };
}
