// The screen with the work area: that of the home folder, or of a session of the
// project in the address. Each has its own arrangement.

import type { Place, Session } from "@goober/protocol";
import { type ReactNode, useEffect, useState } from "react";
import { Name, plainName, plainSession } from "../identifiers/names.tsx";
import { useAll, useOne } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { Empty } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { Icon } from "../shell/icons.tsx";
import { addressOf, go } from "../shell/routes.ts";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { WorkArea } from "../workarea/area.tsx";
import { placeKey } from "../workarea/data/area.ts";
import "../workarea/kinds/all.ts";
import { OpenTerminal } from "../workarea/kinds/terminal.tsx";

const TERMINALS = "terminals";
/** In the address, for what is open before a session has begun. */
const NEW = "new";

/** Of the session of a project that was shown last, or of the home folder. */
export const terminalsAddress = (project?: string): string =>
  addressOf(TERMINALS, ...(project === undefined ? [] : [project]));

const TerminalIcon = () => (
  <Icon>
    <path d="M2 3h12v10H2zM4.500 6l2 2-2 2M8.500 10.500h3" />
  </Icon>
);

function Terminals({ rest: [project, session] }: { rest: readonly string[] }) {
  return (
    <Ready>
      {project === undefined ? (
        <>
          <Choices>
            <ProjectChoice project={undefined} />
          </Choices>
          <Area place="home" project={undefined} />
        </>
      ) : (
        <OfProject key={project} id={project} wanted={session} />
      )}
    </Ready>
  );
}

function OfProject({ id, wanted }: { id: string; wanted: string | undefined }) {
  const project = useOne("projects", id);
  const sessions = [...useAll("sessions").values()]
    .filter((each) => each.project_id === id)
    .filter((each) => each.state === "open" || each.id === wanted)
    .sort((a, b) => b.created_at - a.created_at);
  const last = useLastSession(wanted === undefined ? id : undefined);
  if (project === undefined)
    return (
      <Empty>
        <p>This project isn't here. It may never have been, or not any more.</p>
        <a href={placeOf.everything}>All projects</a>
      </Empty>
    );
  // Which one that was is not known yet.
  if (wanted === undefined && last === undefined)
    return <p className="empty">Looking for what was open here.</p>;
  const session =
    wanted === undefined
      ? (sessions.find((each) => each.id === last) ?? sessions[0])
      : sessions.find((each) => each.id === wanted);
  if (session === undefined && wanted !== undefined && wanted !== NEW)
    return (
      <Empty>
        <p>This session isn't here. It may never have been, or not any more.</p>
        <a href={terminalsAddress(id)}>
          Other terminals of <Name of={project.name} />
        </a>
      </Empty>
    );
  const place: Place = session ? { session: session.id } : { new: id };
  return (
    <>
      <Choices>
        <ProjectChoice project={id} />
        <SessionChoice {...{ project: id, sessions, session }} />
      </Choices>
      {session && <Shown session={session.id} />}
      <Area key={placeKey(place)} place={place} project={id} />
    </>
  );
}

/** Null when no session of the project was ever shown. */
function useLastSession(project: string | undefined) {
  const [last, setLast] = useState<string | null>();
  useEffect(() => {
    if (project === undefined) return;
    let isWanted = true;
    call("work_layout.last", { project_id: project })
      .then(({ session_id }) => session_id)
      // Then it is the newest one.
      .catch(() => null)
      .then((found) => {
        if (isWanted) setLast(found);
      });
    return () => {
      isWanted = false;
    };
  }, [project]);
  return last;
}

/** The engine keeps which one was shown last. */
function Shown({ session }: { session: string }) {
  useEffect(() => {
    // Nothing is lost without it.
    call("work_layout.touch", { place: { session } }).catch(() => {});
  }, [session]);
  return null;
}

const Choices = ({ children }: { children: ReactNode }) => (
  <Slot name="crumbs">
    <div className="terminal-choices">{children}</div>
  </Slot>
);

/** Where new terminals start, and whose are shown. */
function ProjectChoice({ project }: { project: string | undefined }) {
  const projects = [...useAll("projects").values()].filter(
    ({ id, state }) => state === "open" || id === project,
  );
  return (
    <label className="terminal-where">
      <span>Terminals in</span>
      <select
        className="input"
        value={project ?? ""}
        onChange={({ target }) =>
          go(TERMINALS, ...(target.value === "" ? [] : [target.value]))
        }
      >
        <option value="">your home folder</option>
        {projects.map(({ id, name }) => (
          <option key={id} value={id} dir="auto">
            {plainName(name)}
          </option>
        ))}
      </select>
    </label>
  );
}

function SessionChoice({
  project,
  sessions,
  session,
}: {
  project: string;
  sessions: readonly Session[];
  session: Session | undefined;
}) {
  return (
    <label className="terminal-where">
      <span>for</span>
      <select
        className="input"
        aria-label="Session"
        value={session?.id ?? NEW}
        onChange={({ target }) => go(TERMINALS, project, target.value)}
      >
        {sessions.map((each) => (
          <option key={each.id} value={each.id} dir="auto">
            {plainSession(each)}
          </option>
        ))}
        <option value={NEW}>a new session</option>
      </select>
    </label>
  );
}

function Area({
  place,
  project,
}: {
  place: Place;
  project: string | undefined;
}) {
  return (
    <div className="terminals">
      <h1 className="unseen">Terminals</h1>
      <WorkArea
        place={place}
        project={project}
        label="Work area"
        empty={<NoTerminal />}
      />
    </div>
  );
}

/** Only for the home folder. A session always has a tab of its own. */
const NoTerminal = () => (
  <>
    <h2>No terminal is open here</h2>
    <p className="soft">
      One starts in your home folder. It keeps running when you go somewhere
      else or close this window.
    </p>
    <OpenTerminal place="home" project={undefined} />
  </>
);

export const terminals: Screen = {
  id: TERMINALS,
  label: "Terminals",
  icon: <TerminalIcon />,
  place: "start",
  Component: Terminals,
};
