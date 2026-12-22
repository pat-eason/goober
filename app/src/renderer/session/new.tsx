// The tab of a session that is still to begin: who will answer, and the field
// for the first message.

import type { Project } from "@goober/protocol";
import { useEffect, useMemo, useRef } from "react";
import { Composer, type ComposerHandle } from "../chat/composer.tsx";
import { stillToAnswer } from "../chat/data/mentions.ts";
import { useDraft, useToday } from "../chat/data/talk.ts";
import { offeredProjects } from "../home/choices.ts";
import { needOf } from "../home/needs.ts";
import { Folder, Missing } from "../home/start.tsx";
import { useTroubles } from "../home/troubles.ts";
import { plainName } from "../identifiers/names.tsx";
import { useAll, useLimits } from "../nav/data/workspace.ts";
import { goTo, here, placeOf } from "../nav/places.ts";
import { Problem, useAction } from "../settings/parts/parts.tsx";
import { signsOf } from "../workarea/keys.ts";
import { beginIn, draftOfNew, useWho } from "./begin.ts";

const names = new Intl.ListFormat("en");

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
  const text = useDraft(line);
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const agents = [...useAll("agents").values()];
  const who = useWho(project);
  const { all, lead } = who;
  const [limits, today] = [useLimits(), useToday()];
  const need = needOf({
    channels: { all: channels.size, open: [project.channel_id] },
    projects: {
      all: projects.size,
      open: offeredProjects(projects, channels, id).length,
    },
    agents: {
      all: agents.length,
      open: agents.filter(({ archived }) => !archived).length,
    },
    limits,
    today,
    asked: stillToAnswer(text, all, lead).map(({ agent }) => agent),
    troubles: useTroubles(all.map(({ agent }) => agent)),
    from: here(),
  });
  // Whoever has everything else is one step away from their session.
  const limitsMissing = need?.code === "limits_not_set";

  const panel = useRef<HTMLDivElement>(null);
  const field = useRef<ComposerHandle>(null);
  useEffect(() => {
    if (turned > 0 && !panel.current?.contains(document.activeElement))
      // After the frame around it, which takes the keyboard first.
      queueMicrotask(() => field.current?.focus());
  }, [turned]);

  const start = useAction("Not started.");
  const begin = async (text: string) => {
    const session = await beginIn(id, who, text);
    // Going back leads to what was before, and not to another new session.
    if (location.hash === placeOf.newIn(id))
      location.replace(placeOf.session(session));
  };
  const send = (text: string): boolean => {
    if ((need && !limitsMissing) || lead === undefined)
      panel.current?.querySelector<HTMLElement>(".home-need .button")?.focus();
    else if (limitsMissing) goTo(placeOf.firstLimits(here()));
    else void start.run(() => begin(text));
    // The text stays until the session is there.
    return false;
  };

  return (
    <div className="new-session" ref={panel}>
      <div className="new-session-about">
        <h2>A new session in {plainName(project.name)}</h2>
        {lead && (
          <p>
            {all.length === 1
              ? `${plainName(lead.agent.name)} takes part and answers you.`
              : `${names.format(all.map(({ agent }) => plainName(agent.name)))} take part. ${plainName(lead.agent.name)} answers when you don't mention anyone.`}{" "}
            Write what you want to work out.
          </p>
        )}
        <p className="soft">
          Nothing is sent, and nothing costs anything, until you send it.
          Terminals open here as tabs, from + at the top right.{" "}
          <span className="code">{signsOf("new_terminal")}</span> opens one.
        </p>
      </div>
      <div className="talk-end">
        <div className="new-session-need">
          {need ? (
            <Missing key={need.code} need={need} />
          ) : (
            <Folder project={project} />
          )}
        </div>
        <Composer
          ref={field}
          line={line}
          label="Message for a new session"
          hint="Write what this session is about"
          participants={all}
          lead={lead}
          send={send}
          busy={false}
          action={{
            name: "Start",
            busy: start.busy,
            ready: (!need || limitsMissing) && lead !== undefined,
          }}
          // What is missing is said above the field.
          nobody=""
        />
        {start.problem !== undefined && <Problem>{start.problem}</Problem>}
      </div>
    </div>
  );
}
