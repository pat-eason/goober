// Everything about one project.

import type { CodingTool, Project, ProjectPurge } from "@goober/protocol";
import { useState } from "react";
import { ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { IdentityPicker } from "../identifiers/picker.tsx";
import {
  moveProject,
  purgeProject,
  setLook,
  setProjectOpen,
  updateProject,
  useAll,
  useOne,
  useSetting,
} from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { PutAwayRow } from "./parts/archive-row.tsx";
import { Confirm } from "./parts/confirm.tsx";
import { Deleted, OUT_OF_REACH } from "./parts/delete-text.tsx";
import { forgetMessages } from "./parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Page,
  Problem,
  Row,
  Section,
  useSaving,
} from "./parts/parts.tsx";
import { SavedChoice, SavedText, UNCHANGED } from "./parts/saved.tsx";
import { TOOL_NAMES } from "./tools.tsx";

export function ProjectSettings({ project }: { project: Project }) {
  const { id, name, purpose, color, icon, channel_id, workspace } = project;
  const closed = project.state === "closed";
  const purged = name === "purged";
  const look = useSaving(UNCHANGED);
  const session = [...useAll("sessions").values()].find(
    ({ project_id }) => project_id === id,
  );
  // It can be in an archived one, and can only be moved to the others.
  const channels = [...useAll("channels").values()].filter(
    ({ id, archived }) => !archived || id === channel_id,
  );
  return (
    <Page
      mark={<ProjectMark color={color} icon={icon} size="page" />}
      title={<Name of={name} />}
      lead={
        purged
          ? "Project settings. Its name and folder were deleted for good."
          : closed
            ? "Project settings. It is closed, so its name and texts can't change."
            : "Project settings"
      }
      end={<ButtonLink href={placeOf.project(id)}>Open project</ButtonLink>}
    >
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
            value={channel_id}
            options={channels.map(({ id, name, archived }) => [
              id,
              archived ? `${plainName(name)}, archived` : plainName(name),
            ])}
            save={(channel) => moveProject(id, channel)}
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
          {session && (
            <div className="preview-session">
              <p className="preview-title">
                <Name of={session.title} none="Untitled session" />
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
            <Tool project={project} disabled={closed} />
          </Section>
          <Agents channel={channel_id} />
        </>
      )}
      <div>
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

function Tool({ project, disabled }: { project: Project; disabled: boolean }) {
  const usual = useSetting("tools.build_with") ?? "claude";
  const tools = Object.entries(TOOL_NAMES) as [CodingTool, string][];
  return (
    <SavedChoice<CodingTool | "">
      label="Coding tool for new builds"
      disabled={disabled}
      value={project.coding_tool ?? ""}
      options={[["", `${TOOL_NAMES[usual]}, from Settings`], ...tools]}
      save={(coding_tool) => updateProject({ id: project.id, coding_tool })}
    />
  );
}

/** Who a new session here starts with. They come from the channel. */
function Agents({ channel: id }: { channel: string }) {
  const channel = useOne("channels", id);
  const agents = useAll("agents");
  const names = (channel?.agents ?? []).flatMap((id) => {
    const agent = agents.get(id);
    return agent && !agent.archived ? [plainName(agent.name)] : [];
  });
  const from = plainName(channel?.name);
  return (
    <Section
      title="Agents"
      note={
        names.length === 0
          ? `There is nobody in ${from} yet, so nobody would answer here.`
          : `${new Intl.ListFormat("en").format(names)} ${names.length === 1 ? "comes" : "come"} from ${from}.`
      }
    >
      <div className="buttons">
        <ButtonLink href={placeOf.channel(id)}>Channel settings</ButtonLink>
      </div>
    </Section>
  );
}

const counted = (count: number, one: string, many: string) =>
  `${count.toLocaleString("en")} ${count === 1 ? one : many}`;

/** Deletes what the project is called and where it is. The rest stays. */
function Purge({ project: { id, name } }: { project: Project }) {
  const [asking, setAsking] = useState(false);
  const [result, setResult] = useState<ProjectPurge>();
  const job = async () => {
    setResult(await purgeProject(id));
    // The one about closing it has its name, and an Undo that can't work now.
    forgetMessages();
  };
  const purged = name === "purged";
  return (
    <>
      <Row
        end={
          <Button onClick={() => (purged ? void job() : setAsking(true))}>
            {purged ? "Show what was kept" : "Delete"}
          </Button>
        }
      >
        <About
          name={
            purged
              ? "The name and folder of this project were deleted"
              : "Delete its name and folder from Goober"
          }
          note={
            purged
              ? "It can't be opened again. What was said in it stays."
              : "For good. The files in the folder and what was said in sessions stay."
          }
        />
      </Row>
      {result && (
        <div className="card">
          <div className="stack">
            <Deleted result={result} again={job}>
              The name, purpose and folder are deleted for good.
            </Deleted>
            <div>
              <p>Goober kept what was said in this project:</p>
              <ul className="kept">
                <li>{counted(result.kept.messages, "message", "messages")}</li>
                <li>
                  {counted(
                    result.kept.titles,
                    "title of a session or thread",
                    "titles of sessions and threads",
                  )}
                </li>
                <li>
                  {counted(
                    result.kept.briefs,
                    "instruction to a coding run",
                    "instructions to coding runs",
                  )}
                </li>
              </ul>
              <p className="note">Any of it can repeat the project's name.</p>
            </div>
          </div>
        </div>
      )}
      {asking && (
        <Confirm
          title={`Delete the name and folder of ${plainName(name)}?`}
          action="Delete them for good"
          run={job}
          close={() => setAsking(false)}
        >
          <p>
            What goes: the project's name, what it's for, the path of its
            folder, and every earlier version of these. The project can't be
            opened again.
          </p>
          <p>
            What stays: the folder on your Mac with everything in it, and in
            Goober the project's sessions with their messages and titles. Those
            can repeat the project's name.
          </p>
          <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
        </Confirm>
      )}
    </>
  );
}
