// Making a channel. A project is in workspaces/new-project.tsx, and a session
// begins in home/start.tsx.

import { useState } from "react";
import { Name, written } from "../identifiers/names.tsx";
import { CreateForm } from "../settings/parts/form.tsx";
import { Page, TextField } from "../settings/parts/parts.tsx";
import { Toggle } from "../settings/parts/saved.tsx";
import { createChannel, useAll } from "./data/workspace.ts";
import { goTo, placeOf } from "./places.ts";
import { Trail } from "./trail.tsx";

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
