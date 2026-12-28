// The way to the plan of a session, from wherever somebody clicks on it. It has
// one tab at most, so it is brought to the front when it is there, and nothing
// else in the area moves.

import { explain } from "../../nav/data/problems.ts";
import { toast } from "../../settings/parts/messages.ts";
import { areaOf } from "../data/areas.ts";
import { openTab } from "../open-tab.ts";
import { documentIn, type PlanView, planView, showView } from "./view.ts";

/** Without a view it is as it was left. */
export function openPlan(session: string, view?: PlanView): void {
  // Whoever goes to the plan wants all of it, and not the document they read last.
  const isRead = documentIn(planView(session)) !== undefined;
  const to = view ?? (isRead ? "page" : undefined);
  if (to !== undefined) showView(session, to);
  const area = areaOf({ session });
  openTab("plan", session, "pane_in_use", { area, keyboard: true }).catch(
    (error) => toast({ text: explain(error) }),
  );
}
