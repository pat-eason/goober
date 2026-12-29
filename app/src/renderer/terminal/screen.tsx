// The screen with the work area of the home folder. It has terminals and nothing
// else: those of a project are in its sessions, where the talk about them is.

import { useEffect } from "react";
import { WhatIs } from "../guide/link.tsx";
import { marked, Name } from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import { useOne } from "../nav/data/workspace.ts";
import { NEW, placeOf } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { longestWaiting, type Program, useRunning } from "../running/data.ts";
import { TOOL_ASKS, TOOLS_RUN } from "../running/words.ts";
import { wayToProgram } from "../session/address.ts";
import { toast } from "../settings/parts/messages.ts";
import { Button, useAction } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { WorkArea } from "../workarea/area.tsx";
import "../workarea/kinds/all.ts";
import { nameOfTool } from "../workarea/kinds/coding-run.tsx";
import { useFacts } from "../workarea/kinds/kinds.ts";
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
      empty={<Nothing />}
    />
  </div>
);

/**
 * Who comes here with coding tools at work wants to see those, and first of all the
 * one that has stopped for an answer.
 */
function Nothing() {
  const tools = useRunning().filter(({ run }) => run !== undefined);
  const [first] = longestWaiting(tools);
  if (first !== undefined) return <Asks key={first.id} program={first} />;
  if (tools.length === 0) return <NoTerminal />;
  return (
    <>
      <h2>{TOOLS_RUN.title(tools.length)}</h2>
      <p className="soft">{TOOLS_RUN.text}</p>
      <OpenTerminal place="home" project={undefined} />
    </>
  );
}

function Asks({ program: { kind, id, project, run } }: { program: Program }) {
  const { name, given } = useFacts()(kind, id);
  const of = useOne("projects", project ?? "");
  const { busy, run: go } = useAction();
  return (
    <>
      <h2>{TOOL_ASKS.title(nameOfTool(run?.tool ?? ""))}</h2>
      <p className="soft">
        {TOOL_ASKS.works}{" "}
        {given && (
          <>
            {TOOL_ASKS.on} “<bdi>{marked(name)}</bdi>”{" "}
          </>
        )}
        {TOOL_ASKS.in} {of && <Name of={of.name} />}. {TOOL_ASKS.stopped}
      </p>
      <div className="buttons">
        <Button
          weight="main"
          busy={busy}
          onClick={() =>
            void go(async () => {
              try {
                (await wayToProgram(kind, id, project))();
              } catch (error) {
                toast({ text: explain(error) });
              }
            })
          }
        >
          {TOOL_ASKS.go}
        </Button>
        <OpenTerminal place="home" project={undefined} weight="second">
          {TOOL_ASKS.other}
        </OpenTerminal>
      </div>
    </>
  );
}

const NoTerminal = () => (
  <>
    <h2>No terminal in your home folder</h2>
    <p className="soft">
      A new one keeps running when you go somewhere else or close this window.
      For one in the folder of a project, go to a session of that project and
      press ⌘T. All of them are in the list on the left.
    </p>
    <OpenTerminal place="home" project={undefined} />
    <WhatIs idea="coding-tools" />
  </>
);

export const terminals: Screen = {
  id: TERMINALS,
  label: "Terminals",
  icon: <TerminalIcon />,
  place: "start",
  Component: Terminals,
};
