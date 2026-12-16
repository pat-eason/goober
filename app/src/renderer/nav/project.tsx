// The page of a project: its sessions, and where its files are.

import type { Project, Session, WorkspaceState } from "@goober/protocol";
import { ProjectMark } from "../identifiers/marks.tsx";
import { FolderPath, Name, written } from "../identifiers/names.tsx";
import {
  About,
  ButtonLink,
  GoIcon,
  Page,
  Section,
} from "../settings/parts/parts.tsx";
import { newestFirst } from "./data/arrange.ts";
import { useAll } from "./data/workspace.ts";
import { SettingsIcon } from "./icons.tsx";
import { placeOf } from "./places.ts";

const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });

/** What to say about a folder that cannot be used right now. */
const STATES: Partial<Record<WorkspaceState, string>> = {
  creating: "Goober is making it",
  setup_running: "Its setup is running",
  setup_failed: "Its setup didn't finish",
  missing: "It isn't where it was",
  removing: "Goober is moving it to the Trash",
  trashed: "In the Trash",
  forgotten: "Goober gave it up",
};

export function ProjectPage({ project }: { project: Project }) {
  const { id, name, purpose, color, icon, workspace } = project;
  const closed = project.state === "closed";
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
            <ButtonLink weight="main" href={placeOf.newSession(id)}>
              New session
            </ButtonLink>
          )}
        </div>
      }
    >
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
      <Section title="Workspace">
        <dl className="facts">
          <dt>Folder</dt>
          <dd>
            <FolderPath of={workspace.path} />
          </dd>
          {workspace.branch !== null && (
            <>
              <dt>Branch</dt>
              <dd>
                <FolderPath of={workspace.branch} />
              </dd>
            </>
          )}
          {STATES[workspace.state] !== undefined && (
            <>
              <dt>State</dt>
              <dd>{STATES[workspace.state]}</dd>
            </>
          )}
        </dl>
        {workspace.kind === "folder" && workspace.path !== "purged" && (
          <p className="note">
            Folder, not isolated. What runs here works on these files directly.
          </p>
        )}
      </Section>
    </Page>
  );
}

function Sessions({ sessions }: { sessions: readonly Session[] }) {
  return (
    <div>
      {sessions.map(({ id, title, state, created_at }) => (
        <a key={id} className="row" href={placeOf.session(id)}>
          <span className="session-track" data-state={state} />
          <About
            name={<Name of={title} none="Untitled session" />}
            note={`Started ${date.format(created_at)}`}
          />
          <GoIcon />
        </a>
      ))}
    </div>
  );
}
