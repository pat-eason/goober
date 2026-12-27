// What the plan of a session leads to. This is all that the page of a plan knows
// of a handoff.

import { registerHandoffStep } from "../workarea/plan/parts.ts";
import { HandoffPage } from "./page.tsx";
import { FromPlan } from "./ways.tsx";

registerHandoffStep({ Action: FromPlan, Panel: HandoffPage });
