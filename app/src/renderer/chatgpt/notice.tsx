// What the user has to know before a sign-in with ChatGPT: who may learn from what
// agents read, and what a reply can use up. The sentences are the engine's, and
// are the same before the sign-in and in the settings.

import type { SignInNotice } from "@goober/protocol";
import { USAGE_PAGES } from "../providers/place-words.ts";
import { DATA_CONTROLS, OPT_OUT } from "./words.ts";

/** Also by itself, where the user decides what such an agent gets to read. */
export function MayTrain({ text }: { text: string }) {
  return (
    <>
      {text}{" "}
      <a href={DATA_CONTROLS} title={DATA_CONTROLS}>
        {OPT_OUT}
      </a>
    </>
  );
}

export function Notice({
  notice: { training, credits },
}: {
  notice: SignInNotice;
}) {
  return (
    <div className="chatgpt-notice">
      <p>
        <MayTrain text={training} />
      </p>
      <p>
        {credits}{" "}
        <a href={USAGE_PAGES.chatgpt} title={USAGE_PAGES.chatgpt}>
          Your usage at ChatGPT
        </a>
      </p>
    </div>
  );
}
