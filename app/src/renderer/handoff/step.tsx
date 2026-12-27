// What the plan of a session leads to, and the ways there from its conversation.
// This is all that those two know of a handoff: neither needs one to work.

import { registerLeadsTo } from "../threads/leads-to.ts";
import { registerHandoffStep } from "../workarea/plan/parts.ts";
import { HandoffPage } from "./page.tsx";
import { FromConversation, FromMessage, FromPlan } from "./ways.tsx";

registerHandoffStep({ Action: FromPlan, Panel: HandoffPage });
registerLeadsTo({ FromTop: FromConversation, FromMessage });
