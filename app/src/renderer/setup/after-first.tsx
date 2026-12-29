// What comes after talking, said once: below the first answer that somebody gets. It
// goes when they write again or have read it, and with it the first run is over. From
// then on Goober says nothing to them that it doesn't say to everybody.

import type { Message } from "@goober/protocol";
import { useEffect } from "react";
import { useConversation, useShown } from "../chat/data/talk.ts";
import { giveKeys } from "../home/edge.ts";
import { explain } from "../nav/data/problems.ts";
import { setSetting, useAll, useSetting } from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { PlanInWords } from "../tasks/to-plan.tsx";
import { useLeadsTo } from "../threads/leads-to.ts";
import { FIRST_RUN } from "./data.ts";
import "./setup.css";

export const AFTER_FIRST = {
  says: "When you know what to build, put it in the plan and hand it off.",
  read: "Got it",
} as const;

const isOver = () => setSetting(FIRST_RUN, true);

export function AfterFirst({ message }: { message: Message }) {
  const isFirstRun = useSetting(FIRST_RUN) === false;
  const { author, thread_id, state, body, note } = message;
  const isAnswer =
    author === "agent" &&
    thread_id === null &&
    state === "complete" &&
    note === null &&
    body !== null &&
    body !== "purged";
  return isFirstRun && isAnswer ? <Line message={message} /> : null;
}

function Line({ message: { id, session_id } }: { message: Message }) {
  const way = useLeadsTo();
  // One that was begun with a coding tool alone has nobody in it to answer.
  const isOnly = [...useAll("sessions").values()].every(
    (session) => session.id === session_id || session.agents.length === 0,
  );
  const conversation = useConversation({ session: session_id });
  const { waiting } = useShown(conversation);
  const said = [...conversation.messages()];
  const [first] = said;
  const answer = said.findIndex(
    ({ author, state }) => author === "agent" && state === "complete",
  );
  const isFirst =
    isOnly &&
    first !== undefined &&
    // Null while there is one above it that isn't here yet.
    conversation.before(first.id) === undefined &&
    said[answer]?.id === id;
  // Whoever had to ask twice for it has not gone on by that.
  const after = [...said.slice(answer + 1), ...waiting];
  const goesOn = isFirst && after.some(({ author }) => author === "user");
  useEffect(() => {
    // It is asked for again with the next message, should this not work.
    if (goesOn) isOver().catch(() => {});
  }, [goesOn]);
  if (!isFirst || goesOn) return null;
  return (
    <div className="after-first">
      <p>{AFTER_FIRST.says}</p>
      <div>
        <PlanInWords session={session_id} />
        {way && <way.InWords session={session_id} />}
        <Button
          weight="quiet"
          onClick={({ currentTarget }) => {
            const field = currentTarget
              .closest(".session-body")
              ?.querySelector<HTMLElement>("textarea");
            isOver().catch((error) => toast({ text: explain(error) }));
            // The button goes, and the keyboard was on it.
            if (field) giveKeys(field);
          }}
        >
          {AFTER_FIRST.read}
        </Button>
      </div>
    </div>
  );
}
