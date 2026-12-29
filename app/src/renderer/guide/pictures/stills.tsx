// For the ideas that nothing has to move for: what the example looks like in the app.
// The sentence beside each of them says the same.

import type { ReactNode } from "react";
import { SkillIcon } from "../../chat/skills/list.tsx";
import { Avatar } from "../../identifiers/marks.tsx";
import { FileIcon } from "../../search/icons.tsx";
import { BranchIcon } from "../../threads/names.tsx";
import {
  COMMAND,
  DONE_WHEN,
  FILE,
  FINCH,
  PLANNER,
  SKILL,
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

/** What each of the two signs has to offer, and a message with both. */
export const AtAndSlash = () => (
  <div className="signs">
    <Offered
      by="@"
      all={[
        [
          <Avatar key="who" name={FINCH.name} place={FINCH.place} />,
          FINCH.name,
        ],
        [<FileIcon key="file" />, FILE],
      ]}
    />
    <Offered
      by="/"
      all={[
        [<SkillIcon key="skill" />, SKILL],
        [<BranchIcon key="thread" />, "Start a thread"],
      ]}
    />
    <p className="signs-message">
      <span className="signs-skill">/{SKILL}</span> @{FINCH.name}, does{" "}
      <span className="code">src/{FILE}</span> round twice?
    </p>
  </div>
);

const Offered = ({
  by,
  all,
}: {
  by: string;
  all: readonly [icon: ReactNode, name: string][];
}) => (
  <div className="signs-offer">
    <p className="signs-key code">{by}</p>
    {all.map(([icon, name]) => (
      <p key={name} className="signs-one">
        <span className="signs-icon">{icon}</span>
        <span>{name}</span>
      </p>
    ))}
  </div>
);
