// The screen of a session: who takes part, what it has cost, and its main line.

import { LIMITS, type Project, type Session } from "@goober/protocol";
import { type ReactNode, useRef, useState } from "react";
import { Avatar } from "../identifiers/marks.tsx";
import {
  Name,
  plainName,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { setSessionState, useAll } from "../nav/data/workspace.ts";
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
import { type Joined, JoinedNotice, JoinForm } from "./join.tsx";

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
  const { burst } = useShown(useConversation({ session: id }));
  const [adding, setAdding] = useState<string>();
  const [joined, setJoined] = useState<Joined>();
  const room = isOpen && session.agents.length < LIMITS.agents;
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
        <Who session={session} />
        {room && adding !== id && (
          <Button ref={addButton} weight="quiet" onClick={() => setAdding(id)}>
            <PlusIcon />
            Add agent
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
              {joined?.session === id && (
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

function Who({ session: { agents: members, lead } }: { session: Session }) {
  const agents = useAll("agents");
  const places = [...agents.keys()];
  return (
    <ul className="session-who" aria-label="Who takes part">
      {members.map((id) => {
        const agent = agents.get(id);
        return (
          <li key={id} data-archived={agent?.archived || undefined}>
            <Avatar name={written(agent?.name)} place={places.indexOf(id)} />
            <Name of={agent?.name} />
            <span className="note" title={agent?.model}>
              {/* Some are called after the place that they are in. */}
              {agent?.archived ? "archived" : agent?.model.split("/").at(-1)}
            </span>
            {id === lead && members.length > 1 && (
              <span className="unseen">, answers by default</span>
            )}
          </li>
        );
      })}
    </ul>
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
