// What the user has to know before a sign-in with ChatGPT: who may learn from what
// agents read, and what a reply can use up. The sentences are the engine's, and
// are the same before the sign-in and in the settings.

import type { SignInNotice } from "@goober/protocol";
import { USAGE_PAGES } from "../providers/place-words.ts";
import { DATA_CONTROLS } from "./words.ts";

export function Notice({
  notice: { training, credits },
}: {
  notice: SignInNotice;
}) {
  return (
    <div className="chatgpt-notice">
      <p>
        {training}{" "}
        <a href={DATA_CONTROLS} title={DATA_CONTROLS}>
          Data controls of ChatGPT
        </a>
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
