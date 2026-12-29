// For the ideas that nothing has to move for: what the example looks like in the app.
// The sentence beside each of them says the same.

import {
  COMMAND,
  DONE_WHEN,
  FILE,
  FINCH,
  PLANNER,
  TASK,
  TOOL,
} from "../example.ts";
import { Drawn, Pane, Print, Said } from "./parts.tsx";

export const TwoAgents = () => (
  <div className="still-talk">
    <Said by={PLANNER}>
      <p>Round once for each order.</p>
    </Said>
    <Said>
      <p>@{FINCH.name}, what speaks against that?</p>
    </Said>
    <Said by={FINCH}>
      <p>Old invoices. They were rounded line by line.</p>
    </Said>
  </div>
);

export const ToolAtWork = () => (
  <Pane kind="coding_run" title={TOOL}>
    <Print>
      <p>Edited {FILE}</p>
      <p>Run this command?</p>
      <p>{COMMAND}</p>
      <p>
        <Drawn>Yes</Drawn> <Drawn>No</Drawn>
      </p>
    </Print>
  </Pane>
);

export const PlanKept = () => (
  <Pane kind="plan" title="Plan">
    <div className="entry">
      <p className="soft">Decisions</p>
      <p className="entry-name">When do we round?</p>
      <p>Once, at the end</p>
    </div>
    <div className="entry">
      <p className="soft">Tasks</p>
      <p className="entry-name">
        <span className="soft code">#1</span> {TASK}
      </p>
      <p className="soft">Done when {DONE_WHEN}</p>
    </div>
  </Pane>
);

export const Mentions = () => (
  <div className="field-drawn">
    <p>
      @{FINCH.name}, does <span className="code">src/{FILE}</span> round twice?
    </p>
    <p className="soft">{FINCH.name} answers.</p>
  </div>
);
