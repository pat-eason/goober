// What the plan of a session leads to, and the ways there from its conversation.
// This is all that those two know of a handoff: neither needs one to work.

import { registerLeadsTo } from "../threads/leads-to.ts";
import { registerHandoffStep } from "../workarea/plan/parts.ts";
import { AskedPage, OfTask, Started } from "./asked.tsx";
import { AtWork } from "./at-work.tsx";
import { askedIn } from "./data/asked.ts";
import "./gone.ts";
import { HandoffPage } from "./page.tsx";
import {
  FromConversation,
  FromMessage,
  FromPlan,
  FromThread,
  InWords,
  OfDocument,
} from "./ways.tsx";

registerHandoffStep({
  Action: FromPlan,
  OfDocument,
  Panel: HandoffPage,
  AtWork,
  Started,
  Asked: AskedPage,
  OfTask,
  askedIn,
});
registerLeadsTo({
  FromTop: FromConversation,
  FromThread,
  FromMessage,
  InWords,
});
