// Side questions. The conversation is a track that goes on, and the thread is one that
// leaves it and comes back with a recap.

import type { CSSProperties } from "react";
import { BranchIcon } from "../../threads/names.tsx";
import { FINCH, PLANNER } from "../example.ts";
import { Part, Said } from "./parts.tsx";
import type { Drawing } from "./picture.tsx";
import { beingAt } from "./play.ts";

/** How much of the thread there is, at each step. */
const SAID = [0, 0.3, 0.65, 1];

function Draw({ at }: { at: number | undefined }) {
  return (
    <div className="aside-talk">
      <Part at={at} from={0} until={1} look="aside-main">
        <Said by={PLANNER}>
          <p>Round once for each order.</p>
        </Said>
      </Part>
      <div
        className="aside-thread"
        data-is={beingAt(at, 1, 3)}
        style={{ "--said": SAID[at ?? 3] ?? 1 } as CSSProperties}
      >
        <Part at={at} from={1} until={3} look="aside-name">
          <BranchIcon /> Refunds
          <span className="soft">Thread</span>
        </Part>
        <Part at={at} from={2}>
          <Said>
            <p>@{FINCH.name}, do refunds round the same way?</p>
          </Said>
        </Part>
        <Part at={at} from={3}>
          <Said by={FINCH}>
            <p>Yes. Give back a share of the rounded total.</p>
          </Said>
        </Part>
      </div>
      <Part at={at} from={4} look="aside-main aside-recap">
        <p className="entry-name">
          <BranchIcon /> Refunds came back
        </p>
        <p>Refunds use the rounded total of the order.</p>
      </Part>
    </div>
  );
}

export const SIDE_QUESTION: Drawing = {
  says: "A side question leaves the conversation, and only its recap comes back.",
  steps: [
    { says: `${PLANNER.name} proposes a rule.`, lasts: 1200 },
    { says: "You start a thread for a side question.", lasts: 1300 },
    { says: `You ask ${FINCH.name} there.`, lasts: 1300 },
    { says: `${FINCH.name} answers, and only the thread has it.`, lasts: 1500 },
    { says: "You bring back a recap, and the talk goes on.", lasts: 1700 },
  ],
  Draw,
};
