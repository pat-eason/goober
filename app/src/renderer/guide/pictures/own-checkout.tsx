// Your checkout stays put. The branch leaves the way it does in the form for a new
// project, and each line has the folder below it that it is about.

import type { ReactNode } from "react";
import { FileIcon } from "../../search/icons.tsx";
import { BranchTrack } from "../../workspaces/track.tsx";
import {
  BASE,
  BRANCH,
  FILE,
  FOLDER,
  OTHER_FILE,
  OWN_FOLDER,
} from "../example.ts";
import { Part } from "./parts.tsx";
import type { Drawing } from "./picture.tsx";
import { beingAt } from "./play.ts";

const Folder = ({
  name,
  path,
  end,
}: {
  name: string;
  path: string;
  /** Beside the file that this is all about. */
  end: ReactNode;
}) => (
  <>
    <p className="entry-name">{name}</p>
    <p className="soft code folder-path">{path}</p>
    <p className="folder-file">
      <FileIcon />
      <span className="code">{OTHER_FILE}</span>
    </p>
    <div className="folder-file">
      <FileIcon />
      <span className="code">{FILE}</span>
      {end}
    </div>
  </>
);

function Draw({ at }: { at: number | undefined }) {
  return (
    <div className="checkout">
      <div className="checkout-track" data-is={beingAt(at, 1)}>
        <BranchTrack from={BASE} branch={BRANCH} />
      </div>
      {/* It is lit at the end again: nothing in it has changed. */}
      <Part at={at} from={at === 3 ? 3 : 0} look="folder">
        <Folder
          name="Your checkout"
          path={OWN_FOLDER}
          end={
            <Part at={at} from={3} look="folder-end">
              <span className="soft">as it was</span>
            </Part>
          }
        />
      </Part>
      <Part at={at} from={2} until={3} look="folder">
        <Folder
          name="The project's folder"
          path={FOLDER}
          end={
            <Part at={at} from={3} look="folder-end code">
              <span className="lines-added">+1</span>
              <span className="lines-removed">−1</span>
            </Part>
          }
        />
      </Part>
    </div>
  );
}

export const OWN_CHECKOUT: Drawing = {
  says: "The project has a branch and a folder of its own. Yours stays as it is.",
  steps: [
    { says: `Your checkout is on ${BASE}.`, lasts: 1300 },
    { says: "The project's branch splits off.", lasts: 1300 },
    { says: "Its files get their own folder.", lasts: 1400 },
    { says: `${FILE} changes there, and only there.`, lasts: 2000 },
  ],
  Draw,
};
