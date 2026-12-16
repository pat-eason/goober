// The screen with nothing but terminals: those of the home folder, or of the
// project in the address. A page of a project can have the same tabs among its
// own: see tabs/workbench.tsx.

import { Name, plainName } from "../identifiers/names.tsx";
import { useAll, useOne } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { Button, Empty, useAction } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import { addressOf, go } from "../shell/routes.ts";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { useTerminalsKnown } from "./data.ts";
import { SHELL, useShells } from "./shells.tsx";
import { showTab } from "./tabs/layout.ts";
import { Workbench } from "./tabs/workbench.tsx";

const TERMINALS = "terminals";

/** Of the terminals of a project, or else those of the home folder. */
export const terminalsAddress = (project?: string): string =>
  addressOf(TERMINALS, ...(project === undefined ? [] : [project]));

const TerminalIcon = () => (
  <Icon>
    <path d="M2 3h12v10H2zM4.500 6l2 2-2 2M8.500 10.500h3" />
  </Icon>
);

function Terminals({ rest: [project] }: { rest: readonly string[] }) {
  return (
    <Ready>
      <Where project={project} />
      <Place key={project ?? ""} project={project} />
    </Ready>
  );
}

/** Where new terminals start, and whose are shown. */
function Where({ project }: { project: string | undefined }) {
  const projects = [...useAll("projects").values()].filter(
    ({ id, state }) => state === "open" || id === project,
  );
  return (
    <Slot name="crumbs">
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
    </Slot>
  );
}

function Place({ project: id }: { project: string | undefined }) {
  const place = id === undefined ? "home" : `project/${id}`;
  const project = useOne("projects", id ?? "");
  const known = useTerminalsKnown();
  const { tabs, open } = useShells(place, id);
  const opening = useAction();
  if (id !== undefined && project === undefined)
    return (
      <Empty>
        <p>This project isn't here. It may never have been, or not any more.</p>
        <a href={placeOf.everything}>All projects</a>
      </Empty>
    );
  if (!known) return <p className="empty">Looking for your terminals.</p>;
  return (
    <div className="terminals">
      <h1 className="unseen">Terminals</h1>
      <Workbench
        place={place}
        label="Terminals"
        kinds={[SHELL]}
        tabs={tabs}
        open={open}
        empty={
          <>
            <h2>No terminal is open here</h2>
            <p className="soft">
              One starts in{" "}
              {project ? (
                <>
                  the folder of <Name of={project.name} />
                </>
              ) : (
                "your home folder"
              )}
              . It keeps running when you go somewhere else or close this
              window.
            </p>
            <Button
              weight="main"
              busy={opening.busy}
              onClick={() =>
                opening.run(async () => showTab(place, await open.run(), true))
              }
            >
              {open.label}
            </Button>
            {opening.problem !== undefined && (
              <p className="problem" role="alert">
                {opening.problem}
              </p>
            )}
          </>
        }
      />
    </div>
  );
}

export const terminals: Screen = {
  id: TERMINALS,
  label: "Terminals",
  icon: <TerminalIcon />,
  place: "start",
  Component: Terminals,
};
