// Everything about one project.

import type { Project, Session } from "@goober/protocol";
import { PullRequestSetting } from "../drawer/pull-request/setting.tsx";
import { ProjectMark } from "../identifiers/marks.tsx";
import {
  Name,
  plainName,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { IdentityPicker } from "../identifiers/picker.tsx";
import { useAnswer } from "../nav/data/answer.ts";
import { newestFirst } from "../nav/data/arrange.ts";
import {
  purgeProject,
  setLook,
  setProjectOpen,
  updateProject,
  useAll,
} from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { ReadingSetting } from "../reading/ask.tsx";
import { moveToChannel } from "../reading/newcomers.ts";
import { call } from "../shell/engine.ts";
import { DecisionsSetting, SuggestSetting } from "../tasks/setting.tsx";
import { ProjectTool } from "../tools/project.tsx";
import { WorkspaceLine } from "../workspaces/folder-line.tsx";
import { RemoveRow, WorkspaceSetup } from "../workspaces/project-setup.tsx";
import { PutAwayRow } from "./parts/archive-row.tsx";
import {
  ButtonLink,
  Page,
  Problem,
  Section,
  useSaving,
} from "./parts/parts.tsx";
import { PurgeRow } from "./parts/purge-row.tsx";
import { SavedChoice, SavedText, UNCHANGED } from "./parts/saved.tsx";
import { ProjectAgents } from "./project-agents.tsx";

export function ProjectSettings({ project }: { project: Project }) {
  const { id, name, purpose, color, icon, channel_id, workspace } = project;
  const closed = project.state === "closed";
  const purged = name === "purged";
  const look = useSaving(UNCHANGED);
  const session = useLastUsed(id);
  // It can be in an archived one, and can only be moved to the others.
  const channels = [...useAll("channels").values()].filter(
    ({ id, archived }) => !archived || id === channel_id,
  );
  const hidden = channels.find(({ archived }) => archived);
  return (
    <Page
      mark={<ProjectMark color={color} icon={icon} size="page" />}
      title={<Name of={name} />}
      lead={
        purged
          ? "Project settings. Its name and folder were deleted for good."
          : closed
            ? "Project settings. It is closed, so its name, texts and agents can't change."
            : "Project settings"
      }
      end={<ButtonLink href={placeOf.project(id)}>Open project</ButtonLink>}
    >
      <WorkspaceLine project={project} />
      <div className="stack">
        <div className="two">
          {!purged && (
            <SavedText
              label="Name"
              note={
                workspace.kind === "folder"
                  ? "The folder keeps its name."
                  : "The branch and folder keep their names."
              }
              disabled={closed}
              value={written(name)}
              save={(name) => updateProject({ id, name })}
            />
          )}
          <SavedChoice
            label="Channel"
            note={
              hidden &&
              (hidden.name === "purged"
                ? "The name of this channel was deleted, so this project isn't in the sidebar. Move it to another channel to see it there."
                : "This channel is archived, so this project isn't in the sidebar.")
            }
            value={channel_id}
            options={channels.map(({ id, name, archived }) => [
              id,
              archived && name !== "purged"
                ? `${plainName(name)}, archived`
                : plainName(name),
            ])}
            save={(channel) => moveToChannel(project, channel)}
          />
        </div>
        {!purged && (
          <SavedText
            label="What it's for. Agents here read this."
            lines={3}
            disabled={closed}
            value={written(purpose)}
            save={(purpose) => updateProject({ id, purpose })}
          />
        )}
      </div>
      <div className="stack">
        <IdentityPicker
          color={color}
          icon={icon}
          choose={(change) =>
            void look.run(() => setLook("projects", { id, ...change }))
          }
        >
          <div className="marked">
            <ProjectMark color={color} icon={icon} />
            <Name of={name} />
          </div>
          {session === undefined ? (
            <p className="note">No session is open in this project.</p>
          ) : (
            <div className="preview-session">
              <p className="preview-title">
                <SessionName of={session} />
              </p>
              <p className="marked note">
                <ProjectMark color={color} icon={icon} />
                <Name of={name} />
              </p>
            </div>
          )}
        </IdentityPicker>
        {look.problem !== undefined && <Problem>{look.problem}</Problem>}
      </div>
      {!purged && (
        <>
          <Section title="Building">
            <ProjectTool project={project} disabled={closed} />
            <ReadingSetting project={project} disabled={closed} />
            <SuggestSetting project={project} disabled={closed} />
            <DecisionsSetting project={project} disabled={closed} />
            {!closed && (
              <PullRequestSetting project={id} folder={workspace.id} />
            )}
          </Section>
          <WorkspaceSetup project={project} />
          <ProjectAgents project={project} />
        </>
      )}
      <div>
        <RemoveRow project={project} />
        {!purged && (
          <PutAwayRow
            away={closed}
            labels={[
              { name: "Close this project", button: "Close" },
              { name: "Open this project again", button: "Open again" },
            ]}
            notes={[
              "Nothing new can start in it. Its sessions and files stay as they are.",
              "Its folder has to be where it was.",
            ]}
            said={[
              `${plainName(name)} is closed.`,
              `${plainName(name)} is open again.`,
            ]}
            set={(away) => setProjectOpen(id, !away)}
          />
        )}
        {closed && <Purge project={project} />}
      </div>
    </Page>
  );
}

const readRecent = async () => (await call("session.recent", {})).value;

/** Of the open sessions the one that was used last, or else the newest one. */
function useLastUsed(project: string): Session | undefined {
  const { answer } = useAnswer(readRecent);
  const open = newestFirst(useAll("sessions").values()).filter(
    ({ project_id, state }) => project_id === project && state === "open",
  );
  const recent = answer.state === "answered" ? answer.value : [];
  for (const { id } of recent) {
    const session = open.find((each) => each.id === id);
    if (session) return session;
  }
  return open[0];
}

/** Deletes what the project is called and where it is. The rest stays. */
function Purge({ project: { id, name, workspace } }: { project: Project }) {
  const worktree = workspace.kind === "worktree";
  return (
    <PurgeRow
      purged={name === "purged"}
      row={{
        name: "Delete its name and folder from Goober",
        note: "For good. The files in the folder and what was said in sessions stay.",
      }}
      done={{
        name: "The name and folder of this project were deleted",
        note: "It can't be opened again. What was said in it stays.",
        said: "The name, purpose and folder are deleted for good.",
        kept: "Goober kept what was said in this project:",
        repeats: "Any of it can repeat the project's name.",
      }}
      title={`Delete the name and folder of ${plainName(name)}?`}
      action="Delete them for good"
      purge={async () => {
        const { kept, ...result } = await purgeProject(id);
        return { ...result, remains: { said: kept } };
      }}
    >
      <p>
        What goes: the project's name, what it's for, the path of its folder
        {worktree && ", the name of its branch, the log of its setup"}, its plan
        documents, and every earlier version of these. The project can't be
        opened again.
      </p>
      <p>
        What stays: the folder on your Mac with everything in it
        {worktree && ", its branch"}, and in Goober the project's sessions with
        their messages and titles. Those can repeat the project's name.
      </p>
    </PurgeRow>
  );
}
