// The coding tool that is meant when nobody says which: the project's own, or else
// that of the settings. The engine goes by the same.

import { useOne, useSetting } from "../nav/data/workspace.ts";
import { isRunnable, RUNNABLE, type Runnable } from "./names.ts";

export function useUsualTool(project: string | undefined): Runnable {
  const own = useOne("projects", project ?? "")?.coding_tool;
  const usual = useSetting("tools.build_with");
  const tool = own ?? usual;
  return tool != null && isRunnable(tool) ? tool : RUNNABLE[0];
}
