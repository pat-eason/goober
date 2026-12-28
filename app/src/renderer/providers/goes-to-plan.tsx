// What somebody has to know before an agent gets to read what was there without it.
// On a plan that is whose settings hold for it from then on, and on a ChatGPT plan who
// may learn from it. With any provider it is also that the agent can read a project's
// files, where the user said yes to that before this provider was there. It stands
// beside the button that lets the agent join, and asks nothing.

import type { Session } from "@goober/protocol";
import { type ReactNode, useEffect } from "react";
import { MayTrain } from "../chatgpt/notice.tsx";
import { useNotice } from "../chatgpt/sign-in.tsx";
import { type Comers, useNewReader, type Where } from "../reading/newcomers.ts";
import { announce } from "../settings/parts/messages.ts";
import { isPlan, type PlanId } from "../settings/providers.ts";
import { theirSettings } from "./place-words.ts";
import "./places.css";

/**
 * Something was said in it, so there is something to read. The list doesn't say it
 * of one with a title, so that counts as begun.
 */
export const hasBegun = (session: Session | undefined): boolean =>
  session !== undefined &&
  (session.title !== null || session.first_words !== null);

export function GoesToPlan({
  who,
  where,
  wasSaid,
  before,
}: {
  who: Comers;
  where: Where;
  /** Something was said that they get to read. */
  wasSaid: boolean;
  /** What goes there of that, where nothing around it says so. */
  before?: string | undefined;
}) {
  const files = useNewReader(who, where);
  const { provider } = who;
  if (provider === undefined || !(wasSaid || files)) return null;
  const first = [wasSaid && before, files].filter(Boolean).join(" ");
  // With a key nothing else is different from the agents that are there.
  if (!isPlan(provider))
    return files ? <Line provider={provider} said={first} /> : null;
  return provider === "chatgpt" ? (
    <GoesToChatGpt first={first} />
  ) : (
    <Line
      provider={provider}
      said={`${first} ${theirSettings(provider)}`.trim()}
    />
  );
}

/** In the engine's own words, as before the sign-in. */
function GoesToChatGpt({ first }: { first: string }) {
  const { answer } = useNotice();
  // Without the engine nobody can join either.
  if (answer.state !== "answered") return null;
  const { training } = answer.value;
  return (
    <Line provider="chatgpt" said={`${first} ${training}`.trim()}>
      {first} <MayTrain text={training} />
    </Line>
  );
}

function Line({
  provider,
  said,
  children = said,
}: {
  provider: string;
  said: string;
  children?: ReactNode;
}) {
  useEffect(() => announce(said), [said]);
  return (
    <p className="goes-to-plan" data-provider={provider}>
      {children}
    </p>
  );
}

/** The same at the end of a sentence about somebody who is there by now. */
export function AlsoReads({
  who,
  where,
  inMenu = false,
}: {
  who: Comers;
  where: Where;
  /** Only words. The keyboard gets to no link in there. */
  inMenu?: boolean;
}) {
  const files = useNewReader(who, where);
  const { provider } = who;
  const plan = provider !== undefined && isPlan(provider) ? provider : null;
  // Whose settings hold. Where it is about files, OpenAI's are about training.
  const isAboutTraining = plan === "chatgpt" && files !== undefined;
  return (
    <>
      {files && ` ${files}`}
      {plan && " "}
      {isAboutTraining ? (
        <Training inMenu={inMenu} />
      ) : (
        plan && theirSettings(plan)
      )}
    </>
  );
}

function Training({ inMenu }: { inMenu: boolean }) {
  const { answer } = useNotice();
  if (answer.state !== "answered") return theirSettings("chatgpt");
  const { training } = answer.value;
  return inMenu ? training : <MayTrain text={training} />;
}
