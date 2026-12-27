// The screen with the work area of the home folder. It has terminals and nothing
// else: those of a project are in its sessions, where the talk about them is.

import { useEffect } from "react";
import { NEW, placeOf } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { Icon } from "../shell/icons.tsx";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { WorkArea } from "../workarea/area.tsx";
import "../workarea/kinds/all.ts";
import { OpenTerminal } from "../workarea/kinds/terminal.tsx";
import { TERMINALS } from "./place.ts";

const TerminalIcon = () => (
  <Icon>
    <path d="M2 3h12v10H2zM4.500 6l2 2-2 2M8.500 10.500h3" />
  </Icon>
);

function Terminals({ rest }: { rest: readonly string[] }) {
  const [project, session] = rest;
  return (
    <Ready>
      {project === undefined ? (
        <Home />
      ) : (
        <Moved project={project} session={session} />
      )}
    </Ready>
  );
}

/** An address from when the terminals of a project were here. */
function Moved({
  project,
  session,
}: {
  project: string;
  session: string | undefined;
}) {
  const address =
    session === undefined
      ? placeOf.project(project)
      : session === NEW
        ? placeOf.newIn(project)
        : placeOf.session(session);
  useEffect(() => location.replace(address), [address]);
  return null;
}

const Home = () => (
  <div className="terminals">
    <h1 className="unseen">Terminals</h1>
    <Slot name="crumbs">Terminals in your home folder</Slot>
    <WorkArea
      place="home"
      project={undefined}
      label="Work area"
      empty={<NoTerminal />}
    />
  </div>
);

const NoTerminal = () => (
  <>
    <h2>No terminal in your home folder</h2>
    <p className="soft">
      A new one keeps running when you go somewhere else or close this window.
      For one in the folder of a project, go to a session of that project and
      press ⌘T. All of them are in the list on the left.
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
