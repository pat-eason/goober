// The conversation of a session that began with a coding tool or a terminal. Nobody
// takes part in it before the user writes something. Then those join who are usual
// here, and nobody joins or is asked by itself.

import type { Project, Session } from "@goober/protocol";
import { useMemo } from "react";
import { outbox } from "../chat/data/talk.ts";
import { plainName } from "../identifiers/names.tsx";
import { explainUndone } from "../nav/data/problems.ts";
import { addSessionAgent } from "../nav/data/workspace.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { tabFor } from "../workarea/layout/tree.ts";
import { useWho, type Who } from "./begin.ts";
import { FirstMessage, namesOf } from "./first-message.tsx";

const UNSENT = "Not sent.";

/** Whoever is first answers when nobody is mentioned. */
async function askThem(
  session: string,
  { all, lead }: Who,
  text: string,
): Promise<void> {
  const others = all.filter((each) => each !== lead);
  const line = { session };
  try {
    for (const { id } of lead ? [lead, ...others] : others)
      await addSessionAgent(session, id);
  } catch (error) {
    // This page is gone once one of them is there, and the text is in the field
    // that has taken its place.
    toast({ text: explainUndone(UNSENT, error) });
    return;
  }
  outbox.setDraft(line, "");
  void outbox.send(line, text);
  announce("Sent.");
  // The field that had the keyboard is another one now.
  const area = areaOf(line);
  const { layout } = area.state();
  const tab = layout && tabFor(layout, { kind: "session", ref: session });
  if (tab && document.activeElement === document.body)
    await area.goTo(tab.id, true);
}

export function AskAgents({
  session: { id },
  project,
  turned,
}: {
  session: Session;
  project: Project;
  /** Each time this grows, the keyboard comes here. */
  turned: number;
}) {
  const line = useMemo(() => ({ session: id }), [id]);
  const who = useWho(project);
  const { all, lead } = who;
  return (
    <FirstMessage
      project={project}
      who={who}
      line={line}
      label="Message for your agents"
      hint="Ask about this work"
      turned={turned}
      failed={UNSENT}
      begin={(text) => askThem(id, who, text)}
    >
      <h2>Ask your agents about this work</h2>
      {lead && (
        <p>
          {all.length === 1
            ? `${namesOf(who)} joins and answers when you send something.`
            : `${namesOf(who)} join when you send something. ${plainName(lead.agent.name)} answers when you don't mention anyone.`}{" "}
          Until then nothing is sent, and nothing costs anything.
        </p>
      )}
    </FirstMessage>
  );
}
