// Making a channel, a project in a folder, and a session.

import { useState } from "react";
import { ChannelMark } from "../identifiers/marks.tsx";
import { FolderPath, Name, plainName, written } from "../identifiers/names.tsx";
import { useLimitsFirst } from "../settings/limits-first.ts";
import { CreateForm } from "../settings/parts/form.tsx";
import {
  Button,
  ButtonLink,
  Choice,
  Empty,
  Page,
  Problem,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import { Toggle } from "../settings/parts/saved.tsx";
import { Refusal } from "./data/problems.ts";
import {
  createChannel,
  createProject,
  createSession,
  useAll,
} from "./data/workspace.ts";
import { FolderIcon } from "./icons.tsx";
import { goTo, placeOf } from "./places.ts";
import { Trail } from "./trail.tsx";

const list = new Intl.ListFormat("en");

export function NewChannel() {
  const agents = [...useAll("agents").values()].filter(
    ({ archived }) => !archived,
  );
  const [name, setName] = useState("");
  const [purpose, setPurpose] = useState("");
  /** Everybody, until the user takes somebody out. */
  const [without, setWithout] = useState<readonly string[]>([]);
  const members = agents.filter(({ id }) => !without.includes(id));
  const create = async () => {
    const params = { name, purpose, agents: members.map(({ id }) => id) };
    goTo(placeOf.channel(await createChannel(params)));
  };
  return (
    <>
      <Trail parts={[{ name: "New channel" }]} />
      <Page
        title="New channel"
        lead="For projects that belong together. It gets a colour and an icon, which you can change."
      >
        <CreateForm
          action="Add channel"
          create={create}
          fields={(problem) => (
            <>
              <TextField
                label="Name"
                value={name}
                onText={setName}
                problem={problem("name")}
              />
              <TextField
                label="What it's for. Agents here read this."
                lines={3}
                value={purpose}
                onText={setPurpose}
                problem={problem("purpose")}
              />
              <fieldset className="plain">
                <legend className="label">
                  {agents.length === 0
                    ? "There are no agents yet. You can add them later."
                    : "Who takes part. The first one answers when you don't mention anyone."}
                </legend>
                <div className="rows">
                  {agents.map((agent) => (
                    <Toggle
                      key={agent.id}
                      name={<Name of={agent.name} />}
                      note={`@${written(agent.handle)}`}
                      on={!without.includes(agent.id)}
                      save={async (on) =>
                        setWithout((without) =>
                          on
                            ? without.filter((id) => id !== agent.id)
                            : [...without, agent.id],
                        )
                      }
                    />
                  ))}
                </div>
              </fieldset>
            </>
          )}
        />
      </Page>
    </>
  );
}

export function NewProject({ channel: wanted }: { channel: string }) {
  const channels = [...useAll("channels").values()].filter(
    ({ archived }) => !archived,
  );
  const [chosen, setChosen] = useState(wanted);
  const channel = channels.find(({ id }) => id === chosen) ?? channels[0];
  const [name, setName] = useState("");
  const [purpose, setPurpose] = useState("");
  const [path, setPath] = useState<string>();
  const dialog = useAction();
  const choose = () =>
    dialog.run(async () => {
      const path = await window.goober.chooseFolder();
      // Closed without a choice, so the one from before still counts.
      if (path !== null) setPath(path);
    });
  const create = async () => {
    if (channel === undefined) return;
    if (path === undefined) throw new Refusal("Choose a folder first.", "path");
    const workspace = { kind: "folder", path } as const;
    const params = { channel_id: channel.id, name, purpose, workspace };
    goTo(placeOf.project(await createProject(params)));
  };
  return (
    <>
      <Trail parts={[{ name: "New project" }]} />
      <Page
        title="New project"
        lead="A folder on this Mac, and the sessions about it."
      >
        {channel === undefined ? (
          <Empty>
            <p>A project belongs to a channel, and there is none yet.</p>
            <ButtonLink weight="main" href={placeOf.newChannel}>
              New channel
            </ButtonLink>
          </Empty>
        ) : (
          <CreateForm
            action="Add project"
            create={create}
            fields={(problem) => {
              const about = problem("path") ?? dialog.problem;
              return (
                <>
                  <div className="two">
                    <TextField
                      label="Name"
                      value={name}
                      onText={setName}
                      problem={problem("name")}
                    />
                    <Choice
                      label="Channel"
                      value={channel.id}
                      options={channels.map(({ id, name }) => [
                        id,
                        plainName(name),
                      ])}
                      onChoose={setChosen}
                      problem={problem("channel_id")}
                    />
                  </div>
                  <fieldset className="plain">
                    <legend className="label">Folder</legend>
                    <div className="folder-choice">
                      <Button
                        busy={dialog.busy}
                        data-invalid={about !== undefined || undefined}
                        onClick={() => void choose()}
                      >
                        <FolderIcon />
                        {path === undefined
                          ? "Choose folder"
                          : "Choose another"}
                      </Button>
                      {path !== undefined && <FolderPath of={{ text: path }} />}
                    </div>
                    {about === undefined ? (
                      <p className="note">
                        Folder, not isolated. What runs in this project works on
                        these files directly.
                      </p>
                    ) : (
                      <Problem>{about}</Problem>
                    )}
                  </fieldset>
                  <TextField
                    label="What it's for. Agents here read this."
                    lines={3}
                    value={purpose}
                    onText={setPurpose}
                    problem={problem("purpose")}
                  />
                </>
              );
            }}
          />
        )}
      </Page>
    </>
  );
}

export function NewSession({ project: wanted }: { project: string }) {
  // Agents answer in it, and that costs something.
  useLimitsFirst();
  const channels = useAll("channels");
  const agents = useAll("agents");
  // One in an archived channel is only offered to somebody who comes from it.
  const projects = [...useAll("projects").values()].filter(
    ({ id, state, channel_id }) =>
      state === "open" &&
      (id === wanted || channels.get(channel_id)?.archived === false),
  );
  const [chosen, setChosen] = useState(wanted);
  const project = projects.find(({ id }) => id === chosen) ?? projects[0];
  const [title, setTitle] = useState("");
  const channel = channels.get(project?.channel_id ?? "");
  const extra = (project?.agents ?? []).flatMap((id) => {
    const agent = agents.get(id);
    const joins = agent?.archived === false && !channel?.agents.includes(id);
    return joins ? [plainName(agent.name)] : [];
  });
  const create = async () => {
    if (project === undefined) return;
    goTo(
      placeOf.session(await createSession({ project_id: project.id, title })),
    );
  };
  return (
    <>
      <Trail parts={[{ name: "New session" }]} />
      <Page title="New session">
        {project === undefined ? (
          <Empty>
            <p>A session is about a project, and no project is open.</p>
            <ButtonLink weight="main" href={placeOf.everything}>
              All projects
            </ButtonLink>
          </Empty>
        ) : (
          <CreateForm
            action="Start"
            create={create}
            fields={(problem) => (
              <>
                <Choice
                  label="Project"
                  value={project.id}
                  options={projects.map(({ id, name }) => [
                    id,
                    plainName(name),
                  ])}
                  onChoose={setChosen}
                  problem={problem("project_id")}
                />
                <TextField
                  label="What it's about. You can leave this empty."
                  value={title}
                  onText={setTitle}
                  problem={problem("title")}
                />
                {channel && (
                  <p className="note marked">
                    <ChannelMark color={channel.color} icon={channel.icon} />
                    <span>
                      The agents of <Name of={channel.name} /> take part
                      {extra.length > 0 &&
                        `, and ${list.format(extra)} from this project`}
                      .
                    </span>
                  </p>
                )}
                {problem("agents") !== undefined && (
                  <>
                    <Problem>{problem("agents")}</Problem>
                    <div className="buttons">
                      {channel?.name !== "purged" && (
                        <ButtonLink href={placeOf.channel(project.channel_id)}>
                          Channel settings
                        </ButtonLink>
                      )}
                      <ButtonLink href={placeOf.projectSettings(project.id)}>
                        Project settings
                      </ButtonLink>
                    </div>
                  </>
                )}
              </>
            )}
          />
        )}
      </Page>
    </>
  );
}
