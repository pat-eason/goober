// Whether Goober asks GitHub about a project at all. The user turns it on, with a
// click that the main process has seen: see main/ipc.ts. Nothing else calls this.

import type { PrStatusSwitch } from "@goober/protocol";
import { call } from "../../../shell/engine.ts";

export const setPullRequestStatus = (
  project: string,
  on: boolean,
): Promise<PrStatusSwitch> =>
  call("project.set_pr_status", { id: project, on });
