// The screen of a session: who takes part, what it has cost, and its main line.

import { LIMITS, type Project, type Session } from "@goober/protocol";
import { type ReactNode, useRef, useState } from "react";
import { Who } from "../context-meter/who.tsx";
import { plainName, SessionName } from "../identifiers/names.tsx";
import { setSessionState } from "../nav/data/workspace.ts";
import { SettingsIcon } from "../nav/icons.tsx";
import { placeOf } from "../nav/places.ts";
import { useLimitsFirst } from "../settings/limits-first.ts";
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
import { type Joined, JoinedNotice, JoinForm, noticeFor } from "./join.tsx";

interface SessionProps
  extends Pick<TalkProps, "actions" | "below" | "bar" | "buttons"> {
  session: Session;
  project: Project;
  /** In the header, before what it has cost. */
  tools?: ReactNode;
  /** Beside the main line, such as a thread. It is a flex item. */
  aside?: ReactNode;
  /**
   * The aside has the user's attention. Where there is no room for both it is
   * what is seen, and the main line keeps its place behind it.
   */
  besides?: boolean;
}

/** From so many agents on, their meters need the header for themselves. */
const CROWD = 3;

export function SessionScreen({
  session,
  project,
  tools,
  aside,
  besides = false,
  bar,
  ...extras
}: SessionProps) {
  const { id, state } = session;
  const isOpen = state === "open" && project.state === "open";
  // Whoever opens it wants to talk to somebody. A closed one is only to read.
  useLimitsFirst(isOpen);
  const conversation = useConversation({ session: id });
  const { burst } = useShown(conversation);
  const [adding, setAdding] = useState<string>();
  const [joined, setJoined] = useState<Joined | undefined>(() => noticeFor(id));
  // Once it was asked, its provider has had what was said.
  const wasAsked = [...conversation.messages()].some(
    ({ agent_id }) => agent_id === joined?.agent,
  );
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
        <h1 className="unseen">
          <SessionName of={session} />
        </h1>
        <Who session={session} project={isOpen ? project.id : undefined} />
        {room && adding !== id && (
          <Button
            ref={addButton}
            weight="quiet"
            onClick={() => setAdding(id)}
            title={isCrowded ? "Add agent" : undefined}
          >
            <PlusIcon />
            {/* Several agents need the room themselves. */}
            <span className={isCrowded ? "unseen" : undefined}>Add agent</span>
          </Button>
        )}
        <div className="session-end">
          {tools}
          <SessionCost session={id} writing={burst?.state === "running"} />
          <ButtonLink
            weight="quiet"
            href={placeOf.sessionSettings(id)}
            aria-label="Session settings"
            title="Session settings"
          >
            <SettingsIcon />
          </ButtonLink>
        </div>
      </header>
      {room && adding === id && (
        <JoinForm session={session} close={closeForm} joined={setJoined} />
      )}
      <div className="session-body" data-besides={besides || undefined}>
        <Talk
          {...extras}
          bar={
            <>
              {joined?.session === id && !wasAsked && (
                <JoinedNotice
                  joined={joined}
                  dismiss={() => setJoined(undefined)}
                />
              )}
              {bar}
            </>
          }
          session={session}
          project={project}
          // Not how it began: that would be said again where the user writes.
          name={plainName(session.title, "this session")}
          closed={
            isOpen ? undefined : <Closed session={session} project={project} />
          }
          focus={!besides}
        />
        {aside}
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
