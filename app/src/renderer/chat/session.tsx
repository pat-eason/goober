// The tab of a session: who takes part, what it has cost, and its main line.

import { LIMITS, type Project, type Session } from "@goober/protocol";
import { type ReactNode, useRef, useState } from "react";
import { Who } from "../context-meter/who.tsx";
import { plainName } from "../identifiers/names.tsx";
import { setSessionState } from "../nav/data/workspace.ts";
import { SettingsIcon } from "../nav/icons.tsx";
import { placeOf } from "../nav/places.ts";
import { useLimitsFirst, useUnits } from "../settings/limits-first.ts";
import {
  Button,
  ButtonLink,
  PlusIcon,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { Talk, type TalkProps } from "./conversation.tsx";
import { SessionCost } from "./cost.tsx";
import { useConversation, useShown } from "./data/talk.ts";
import { JoinForm } from "./join.tsx";

interface SessionProps
  extends Pick<
    TalkProps,
    | "actions"
    | "says"
    | "made"
    | "below"
    | "ends"
    | "bar"
    | "buttons"
    | "turned"
  > {
  session: Session;
  project: Project;
  /** In the header, after what it has cost. */
  tools?: ReactNode;
  /** In place of the conversation, as long as nobody takes part. */
  alone?: ReactNode;
}

/** From so many agents on, their meters need the header for themselves. */
const CROWD = 3;
const NOBODY: readonly string[] = [];

export function SessionScreen({
  session,
  project,
  tools,
  alone,
  ...extras
}: SessionProps) {
  const { id, state } = session;
  const isOpen = state === "open" && project.state === "open";
  const isAlone = isOpen && session.agents.length === 0;
  // Whoever opens it wants to talk to somebody. A closed one is only to read, and
  // one without agents is there for a coding tool, which asks for no limits.
  useLimitsFirst(useUnits(isOpen ? session.agents : NOBODY));
  const conversation = useConversation({ session: id });
  const { burst, chunks, waiting } = useShown(conversation);
  const [adding, setAdding] = useState<string>();
  const room = isOpen && session.agents.length < LIMITS.agents;
  const isCrowded = session.agents.length >= CROWD;
  const addButton = useRef<HTMLButtonElement>(null);
  const closeForm = () => {
    setAdding(undefined);
    // The form had the focus. Give it back to the button that opened it.
    requestAnimationFrame(() => {
      if (document.activeElement === document.body) addButton.current?.focus();
    });
  };
  return (
    <div className="session">
      <header className="session-header">
        <Who session={session} project={isOpen ? project.id : undefined} />
        {room && adding !== id && (
          <Button
            ref={addButton}
            weight="quiet"
            data-slash="agent"
            onClick={() => setAdding(id)}
            title="Add agent"
          >
            <PlusIcon />
            {/* Several agents need the room themselves. */}
            <span className={isCrowded ? "unseen" : "word"}>Add agent</span>
          </Button>
        )}
        <div className="session-end">
          {/* Not beside the handoff, which it would seem to be the price of. */}
          <SessionCost
            conversation={conversation}
            session={id}
            writing={burst?.state === "running"}
          />
          {tools}
          <ButtonLink
            weight="quiet"
            data-slash="settings"
            href={placeOf.sessionSettings(id)}
            aria-label="Session settings"
            title="Session settings"
          >
            <SettingsIcon />
          </ButtonLink>
        </div>
      </header>
      {room && adding === id && (
        <JoinForm
          session={session}
          // As the engine lists it, until the messages are here.
          hasBegun={
            session.first_words !== null ||
            chunks.length > 0 ||
            waiting.length > 0
          }
          close={closeForm}
        />
      )}
      <div className="session-body">
        {(isAlone && alone) || (
          <Talk
            {...extras}
            session={session}
            project={project}
            // Not how it began: that would be said again where the user writes.
            name={plainName(session.title, "this session")}
            closed={
              isOpen ? undefined : (
                <Closed session={session} project={project} />
              )
            }
          />
        )}
      </div>
    </div>
  );
}

function Closed({ session, project }: { session: Session; project: Project }) {
  const { busy, problem, run } = useAction();
  if (project.state !== "open")
    return (
      <div className="talk-closed">
        <p className="soft">
          The project is closed, so nothing new can be said here.
        </p>
        <ButtonLink href={placeOf.projectSettings(project.id)}>
          Project settings
        </ButtonLink>
      </div>
    );
  return (
    <div className="talk-closed">
      <p className="soft">
        This session is closed. It can still be read, and it goes on when you
        open it again.
      </p>
      <Button
        busy={busy}
        onClick={() => void run(() => setSessionState(session.id, "open"))}
      >
        Open again
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
