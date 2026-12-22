// The page of a project: its sessions, and where its files are.

import type { Project, Session } from "@goober/protocol";
import { ProjectMark } from "../identifiers/marks.tsx";
import { Name, SessionName, written } from "../identifiers/names.tsx";
import {
  About,
  ButtonLink,
  GoIcon,
  Page,
  Section,
} from "../settings/parts/parts.tsx";
import { WorkspaceDetails } from "../workspaces/details.tsx";
import { MoveProject } from "../workspaces/move-project.tsx";
import { WorkspacePanel } from "../workspaces/workspace-panel.tsx";
import { newestFirst } from "./data/arrange.ts";
import { useAll } from "./data/workspace.ts";
import { SettingsIcon } from "./icons.tsx";
import { placeOf } from "./places.ts";

const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });

export function ProjectPage({ project }: { project: Project }) {
  const { id, name, purpose, color, icon } = project;
  const closed = project.state === "closed";
  // The first thing to do is then in the panel, and only that stands out.
  const isStuck = ["setup_failed", "missing", "trashed"].includes(
    project.workspace.state,
  );
  const all = newestFirst(useAll("sessions").values()).filter(
    ({ project_id }) => project_id === id,
  );
  const open = all.filter(({ state }) => state === "open");
  const ended = all.filter(({ state }) => state !== "open");
  return (
    <Page
      mark={<ProjectMark color={color} icon={icon} size="page" />}
      title={<Name of={name} />}
      lead={closed ? "Closed. Nothing new can start here." : undefined}
      end={
        <div className="buttons">
          <ButtonLink
            href={placeOf.projectSettings(id)}
            aria-label="Project settings"
            title="Project settings"
          >
            <SettingsIcon />
          </ButtonLink>
          {!closed && (
            // Another element, because the background of one would fade under
            // a word that has its new color at once.
            <ButtonLink
              key={isStuck ? "second" : "main"}
              weight={isStuck ? "second" : "main"}
              href={placeOf.newIn(id)}
            >
              New session
            </ButtonLink>
          )}
        </div>
      }
    >
      <MoveProject project={project} />
      <WorkspacePanel project={project} />
      {written(purpose) !== "" && (
        <p className="purpose" dir="auto">
          {written(purpose)}
        </p>
      )}
      <Section title="Sessions">
        {open.length === 0 && (
          <p className="soft">
            {ended.length === 0
              ? "There are none yet."
              : "None of them is open."}
          </p>
        )}
        <Sessions sessions={open} />
      </Section>
      {ended.length > 0 && (
        <Section title="Closed sessions" note="Open one to go on with it.">
          <Sessions sessions={ended} />
        </Section>
      )}
      <WorkspaceDetails project={project} />
    </Page>
  );
}

function Sessions({ sessions }: { sessions: readonly Session[] }) {
  return (
    <div>
      {sessions.map((session) => (
        <a key={session.id} className="row" href={placeOf.session(session.id)}>
          <span className="session-track" data-state={session.state} />
          <About
            name={<SessionName of={session} />}
            note={`Started ${date.format(session.created_at)}`}
          />
          <GoIcon />
        </a>
      ))}
    </div>
  );
}
