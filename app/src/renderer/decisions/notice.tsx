// The message with which Goober tells the agents what the user has decided. What
// they read has fences and rules in it that are there for them. Whoever looks at
// the conversation gets the same in a few words.

import type { DecisionNotice } from "@goober/protocol";
import { written } from "../identifiers/names.tsx";
import { Words } from "../inbox/quote.tsx";
import { TOLD } from "./words.ts";
import "./decisions.css";

export const Notice = ({
  of: { said, question, answer },
}: {
  of: DecisionNotice;
}) => (
  <div className="decision-notice" data-said={said}>
    <p className="soft">
      {TOLD[said]} <Words of={written(question)} />
    </p>
    {answer !== null && (
      <p className="decision-answer">
        <Words of={written(answer)} />
      </p>
    )}
  </div>
);
