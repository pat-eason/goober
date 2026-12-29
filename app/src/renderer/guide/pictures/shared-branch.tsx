// One project, two conversations. It is the list beside every screen, with the word
// for each row at its end, and the branch under it that both conversations share.

import { FolderIcon } from "../../nav/icons.tsx";
import { BranchIcon } from "../../threads/names.tsx";
import { BRANCH, CHANNEL, FOLDER, PROJECT, SESSIONS } from "../example.ts";
import { Marked, Part } from "./parts.tsx";
import type { Drawing } from "./picture.tsx";
import { beingAt } from "./play.ts";

/** Both sessions are lit again when what they share is. */
const session = (at: number | undefined, from: number) => (at === 4 ? 4 : from);

function Draw({ at }: { at: number | undefined }) {
  return (
    <div className="shared">
      <Part at={at} from={0} look="shared-row">
        <Marked as="channel" of={CHANNEL} />
        <span className="soft">Channel</span>
      </Part>
      <Part at={at} from={1} look="shared-row">
        <Marked as="project" of={PROJECT} />
        <span className="soft">Project</span>
      </Part>
      <div className="shared-track" data-is={beingAt(at, 4)}>
        {SESSIONS.map((title, index) => (
          <Part
            key={title}
            at={at}
            from={session(at, 2 + index)}
            look="shared-row shared-stop"
          >
            <span>{title}</span>
            <span className="soft">Session</span>
          </Part>
        ))}
        <Part at={at} from={4} look="shared-end">
          <p>
            <BranchIcon />
            <span className="code">{BRANCH}</span>
          </p>
          <p className="soft">
            <FolderIcon />
            <span className="code">{FOLDER}</span>
          </p>
        </Part>
      </div>
    </div>
  );
}

export const SHARED_BRANCH: Drawing = {
  says: "One channel, one project, two conversations, and one branch for both.",
  steps: [
    { says: `${CHANNEL.name} is a channel.`, lasts: 1100 },
    { says: "The fix is a project in it.", lasts: 1200 },
    { says: "One session looks for the reason.", lasts: 1300 },
    { says: "Another one settles how to round.", lasts: 1400 },
    { says: "Both use the same branch and the same files.", lasts: 2000 },
  ],
  Draw,
};
