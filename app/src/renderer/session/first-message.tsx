// The page of a session in which nothing was said yet: something about it, and at
// the end the field for the first message, with what is still missing before it can
// be sent.

import type { Place, Project, SkillRef } from "@goober/protocol";
import { type ReactNode, useCallback, useEffect, useRef } from "react";
import { ToField } from "../chat/bar.tsx";
import { Composer, type ComposerHandle } from "../chat/composer.tsx";
import type { Line } from "../chat/data/conversation.ts";
import { stillToAnswer } from "../chat/data/mentions.ts";
import { useDraft, useToday } from "../chat/data/talk.ts";
import { UsingPlans } from "../chat/plans.tsx";
import { offeredProjects } from "../home/choices.ts";
import { needOf } from "../home/needs.ts";
import { Folder, Missing } from "../home/start.tsx";
import { useTroubles } from "../home/troubles.ts";
import { plainName } from "../identifiers/names.tsx";
import { useAll, useLimits } from "../nav/data/workspace.ts";
import { goTo, here, placeOf } from "../nav/places.ts";
import { ReadingQuestion, useAsksToRead } from "../reading/ask.tsx";
import { Problem, useAction } from "../settings/parts/parts.tsx";
import { useHasCopyLine } from "../workspaces/copy-line.tsx";
import type { Who } from "./begin.ts";

const names = new Intl.ListFormat("en");

/** Who takes part, for the end of a sentence about them. */
export const namesOf = ({ all }: Who): string =>
  names.format(all.map(({ agent }) => plainName(agent.name)));

export function FirstMessage({
  project,
  who,
  line,
  place,
  label,
  hint,
  turned,
  action,
  failed,
  begin,
  children,
}: {
  project: Project;
  who: Who;
  /** Where the draft is kept. */
  line: Line;
  /** The tabs that this is one of. */
  place: Place;
  label: string;
  hint: string;
  /** Each time this grows, the keyboard comes here. */
  turned: number;
  /** What sending does here, where it is more than that. */
  action?: string;
  /** Said before the reason when it didn't work. */
  failed: string;
  begin: (text: string, skill?: SkillRef) => Promise<unknown>;
  children: ReactNode;
}) {
  const text = useDraft(line);
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const agents = [...useAll("agents").values()];
  const { all, lead } = who;
  const [limits, today] = [useLimits(), useToday()];
  const need = needOf({
    channels: { all: channels.size, open: [project.channel_id] },
    projects: {
      all: projects.size,
      open: offeredProjects(projects, channels, project.id).length,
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
  const hasCopyLine = useHasCopyLine(project);

  const panel = useRef<HTMLDivElement>(null);
  const field = useRef<ComposerHandle>(null);
  const toField = useCallback(() => field.current?.focus(), []);
  useEffect(() => {
    if (turned > 0 && !panel.current?.contains(document.activeElement))
      // After the frame around it, which takes the keyboard first.
      queueMicrotask(() => field.current?.focus());
  }, [turned]);

  const places = useAsksToRead(project);
  const start = useAction(failed);
  const send = (text: string, skill?: SkillRef): boolean => {
    if ((need && !limitsMissing) || lead === undefined)
      panel.current?.querySelector<HTMLElement>(".home-need .button")?.focus();
    else if (limitsMissing) goTo(placeOf.firstLimits(here()));
    else void start.run(() => begin(text, skill));
    // The text stays until it is on its way.
    return false;
  };

  return (
    <div className="new-session" ref={panel}>
      <div className="new-session-about">{children}</div>
      <div className="talk-end">
        {places && (
          <ToField value={toField}>
            <ReadingQuestion project={project} places={places} />
          </ToField>
        )}
        <div className="new-session-need">
          {need ? (
            // Coding tools and terminals are there without an agent.
            <Missing
              key={need.code}
              need={need}
              weight={agents.length === 0 ? "second" : "main"}
            />
          ) : (
            // What is said above the tabs isn't said twice.
            !hasCopyLine && <Folder project={project} />
          )}
        </div>
        <Composer
          ref={field}
          line={line}
          label={label}
          hint={hint}
          participants={all}
          project={project}
          place={place}
          lead={lead}
          after={<UsingPlans participants={all} />}
          isHeld={need !== undefined && !limitsMissing}
          send={send}
          busy={false}
          action={{
            name: action ?? "Send",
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
