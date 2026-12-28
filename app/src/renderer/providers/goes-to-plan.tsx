// What somebody has to know before an agent on a plan gets to read what was said
// without it: whose settings hold for that from then on, and on a ChatGPT plan who
// may learn from it. It stands beside the button that lets the agent join, and asks
// nothing. Agents with a key bring none of this.

import type { Session } from "@goober/protocol";
import { type ReactNode, useEffect } from "react";
import { useNotice } from "../chatgpt/sign-in.tsx";
import { DATA_CONTROLS } from "../chatgpt/words.ts";
import { announce } from "../settings/parts/messages.ts";
import { isPlan } from "../settings/providers.ts";
import { theirSettings } from "./place-words.ts";
import "./places.css";

/**
 * Something was said in it, so there is something to read. The list doesn't say it
 * of one with a title, so that counts as begun.
 */
export const hasBegun = (session: Session | undefined): boolean =>
  session !== undefined &&
  (session.title !== null || session.first_words !== null);

/** `before` says what goes there, where nothing around it does. */
export function GoesToPlan({
  provider,
  before,
}: {
  provider: string | undefined;
  before?: string;
}) {
  if (provider === undefined || !isPlan(provider)) return null;
  return provider === "chatgpt" ? (
    <GoesToChatGpt before={before} />
  ) : (
    <Line plan={provider} before={before} text={theirSettings(provider)} />
  );
}

/** In the engine's own words, as before the sign-in. */
function GoesToChatGpt({ before }: { before: string | undefined }) {
  const { answer } = useNotice();
  // Without the engine nobody can join either.
  if (answer.state !== "answered") return null;
  return (
    <Line plan="chatgpt" before={before} text={answer.value.training}>
      {" "}
      <a href={DATA_CONTROLS} title={DATA_CONTROLS}>
        How to opt out
      </a>
    </Line>
  );
}

function Line({
  plan,
  before,
  text,
  children,
}: {
  plan: string;
  before: string | undefined;
  text: string;
  children?: ReactNode;
}) {
  const said = before === undefined ? text : `${before} ${text}`;
  useEffect(() => announce(said), [said]);
  return (
    <p className="goes-to-plan" data-plan={plan}>
      {said}
      {children}
    </p>
  );
}
