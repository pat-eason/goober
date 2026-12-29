// The tab of a session that is still to begin: the coding tools and the terminal
// that work can start with, and who will answer in a conversation, with the field
// for its first message.

import type { Project } from "@goober/protocol";
import { useMemo } from "react";
import { plainName } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import { beginIn, draftOfNew, useWho } from "./begin.ts";
import { FirstMessage, namesOf } from "./first-message.tsx";
import { StartWith } from "./start-with.tsx";

export function NewSession({
  project,
  turned,
}: {
  project: Project;
  /** Each time this grows, the keyboard comes here. */
  turned: number;
}) {
  const { id } = project;
  const line = useMemo(() => draftOfNew(id), [id]);
  const place = useMemo(() => ({ new: id }), [id]);
  const who = useWho(project);
  const { all, lead } = who;
  return (
    <FirstMessage
      project={project}
      who={who}
      line={line}
      place={place}
      label="Message for a new session"
      hint="Write what this session is about"
      turned={turned}
      action="Start"
      failed="Not started."
      begin={async (text, skill) => {
        const session = await beginIn(id, who, text, skill);
        // Going back leads to what was before, and not to another new session.
        if (location.hash === placeOf.newIn(id))
          location.replace(placeOf.session(session));
      }}
    >
      <h2>A new session in {plainName(project.name)}</h2>
      <StartWith project={project} />
      {lead && (
        <p>
          Or talk it over first.{" "}
          {all.length === 1
            ? `${namesOf(who)} takes part and answers you.`
            : `${namesOf(who)} take part. ${plainName(lead.agent.name)} answers when you don't mention anyone.`}{" "}
          No agent reads or answers anything until you send it.
        </p>
      )}
    </FirstMessage>
  );
}
