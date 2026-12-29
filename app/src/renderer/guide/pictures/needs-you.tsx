// Something needs you: a small window of the app. The user is in a conversation while
// two coding tools work, and one of them stops with a question.

import { Logo, WaitingDot } from "../../shell/icons.tsx";
import { KindIcon } from "../../workarea/kinds/icon.tsx";
import {
  COMMAND,
  FINCH,
  OTHER,
  OTHER_TOOL,
  PROJECT,
  SESSIONS,
  TOOL,
} from "../example.ts";
import { Drawn, Marked, Pane, Part, Print, Said, Then } from "./parts.tsx";
import type { Drawing } from "./picture.tsx";
import { beingAt } from "./play.ts";

function Draw({ at }: { at: number | undefined }) {
  const isAsking = at === undefined || at >= 1;
  /** In the terminal. Still, it is there too: that is where all of this leads. */
  const isThere = at === undefined || at >= 4;
  return (
    <div className="needs">
      <div className="needs-top">
        <Logo />
        <span className="needs-crumb">{PROJECT.name}</span>
        <Part at={at} from={2} until={3} look="needs-count">
          <WaitingDot />1 waiting
        </Part>
        <Part at={at} from={2} until={3} look="needs-next">
          <span className="needs-key" data-is={beingAt(at, 3)}>
            Next <kbd>⌘U</kbd>
          </span>
        </Part>
      </div>
      <div className="needs-list">
        <p className="soft">Running</p>
        <Part at={at} from={0} until={1} look="needs-run">
          <Marked as="project" of={PROJECT} />
          <p>
            <KindIcon kind="coding_run" />
            <span>
              {TOOL}
              <span className="needs-state">
                <Then
                  at={at}
                  from={1}
                  first={<span className="soft">At work</span>}
                  second="Asking you something"
                />
              </span>
            </span>
            <span
              className="part needs-dot"
              data-is={isAsking ? "lit" : "before"}
            >
              <WaitingDot />
            </span>
          </p>
        </Part>
        <Part at={at} from={0} look="needs-run">
          <Marked as="project" of={OTHER} />
          <p>
            <KindIcon kind="coding_run" />
            <span>
              {OTHER_TOOL}
              <span className="needs-state soft">At work</span>
            </span>
          </p>
        </Part>
      </div>
      <div className="needs-screens">
        <div
          className="needs-screen"
          data-is={isThere ? "gone" : beingAt(at, 0)}
        >
          <Pane kind="session" title={SESSIONS[1]}>
            <Said by={FINCH}>
              <p>Half up is what your invoices use.</p>
            </Said>
          </Pane>
        </div>
        <div
          className="needs-screen"
          data-is={isThere ? beingAt(at, 4) : "gone"}
        >
          <Pane kind="coding_run" title={TOOL}>
            <Print>
              <p>Run this command?</p>
              <p>{COMMAND}</p>
              <p>
                <Drawn>Yes</Drawn> <Drawn>No</Drawn>
              </p>
            </Print>
          </Pane>
        </div>
      </div>
    </div>
  );
}

export const NEEDS_YOU: Drawing = {
  says: "A coding tool that has a question is counted at the top, one key away.",
  steps: [
    { says: "Two coding tools are at work.", lasts: 1400 },
    { says: "One stops with a question.", lasts: 1300 },
    { says: "It is counted at the top.", lasts: 1400 },
    { says: "You press ⌘U.", lasts: 900 },
    { says: "You are in its terminal, and answer there.", lasts: 2000 },
  ],
  Draw,
};
