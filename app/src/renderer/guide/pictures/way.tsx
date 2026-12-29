// From question to change: the whole way in one picture. Its three places are three
// stops on one track, and each step lights up what is new.

import type { ReactNode } from "react";
import { CheckIcon } from "../../shell/icons.tsx";
import {
  AFTER,
  BEFORE,
  COMMAND,
  DONE_WHEN,
  FILE,
  PLANNER,
  SESSIONS,
  TASK,
  TEST,
  TOOL,
} from "../example.ts";
import { Drawn, Pane, Part, Print, Said } from "./parts.tsx";
import type { Drawing } from "./picture.tsx";
import { beingAt } from "./play.ts";

function Stage({
  at,
  from,
  name,
  children,
}: {
  at: number | undefined;
  /** Its first step. Each has two. */
  from: number;
  name: string;
  children: ReactNode;
}) {
  const being = beingAt(at, from, from + 1);
  return (
    <div className="way-stage">
      <p className="way-stop" data-is={being}>
        <span className="part" data-is={being}>
          {name}
        </span>
      </p>
      {children}
    </div>
  );
}

function Draw({ at }: { at: number | undefined }) {
  return (
    <div className="way">
      <Stage at={at} from={0} name="Talk">
        <Pane kind="session" title={SESSIONS[0]} being={beingAt(at, 0, 1)}>
          <Part at={at} from={0}>
            <Said>
              <p>Why is the cart total a cent off?</p>
            </Said>
          </Part>
          <Part at={at} from={1}>
            <Said by={PLANNER}>
              <p>
                Each line is rounded on its own. Round once, and this test
                passes:
              </p>
              <Print>{TEST}</Print>
            </Said>
          </Part>
        </Pane>
      </Stage>
      <Stage at={at} from={2} name="Plan">
        <Pane kind="plan" title="Plan" being={beingAt(at, 2, 3)}>
          <Part at={at} from={2} look="entry">
            <p className="entry-name">
              <span className="soft code">#1</span> {TASK}
            </p>
            <p className="more soft">Done when {DONE_WHEN}</p>
          </Part>
          <Part at={at} from={3} look="sheet">
            <p className="entry-name">Check what {TOOL} gets</p>
            <p className="more soft">The task, the test and the folder</p>
            <Drawn weight="main">Start {TOOL}</Drawn>
          </Part>
        </Pane>
      </Stage>
      <Stage at={at} from={4} name="Build">
        <Pane kind="coding_run" title={TOOL} being={beingAt(at, 4, 5)}>
          <Part at={at} from={4}>
            <Print>
              <p className="more">Edited {FILE}</p>
              <p className="more">{COMMAND}</p>
              <p className="passes">
                <CheckIcon /> 1 test passed
              </p>
            </Print>
          </Part>
          <Part at={at} from={5} look="changed">
            <p className="changed-file">
              <span className="code">{FILE}</span>
              <span className="lines code">
                <span className="lines-added">+1</span>
                <span className="lines-removed">−1</span>
              </span>
            </p>
            <p className="line code" data-line="removed">
              {BEFORE}
            </p>
            <p className="line code" data-line="added">
              {AFTER}
            </p>
          </Part>
        </Pane>
      </Stage>
    </div>
  );
}

export const WAY: Drawing = {
  says: "You talk it through, save what to build, and check the change at the end.",
  steps: [
    { says: "You ask why the total is a cent off.", lasts: 1200 },
    {
      says: `${PLANNER.name} finds the reason and suggests a test.`,
      lasts: 1600,
    },
    { says: "You save it as a task in the plan.", lasts: 1200 },
    { says: `You check what ${TOOL} gets, and start it.`, lasts: 1300 },
    {
      says: `${TOOL} works in its terminal until the test passes.`,
      lasts: 1300,
    },
    { says: "You look at what changed, line by line.", lasts: 1400 },
  ],
  Draw,
};
