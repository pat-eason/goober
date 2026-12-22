// Making a channel. A project is in workspaces/new-project.tsx, and a session
// begins in home/start.tsx.

import { Avatar } from "../identifiers/marks.tsx";
import { Name, written } from "../identifiers/names.tsx";
import { CreateForm } from "../settings/parts/form.tsx";
import { ButtonLink, Page, TextField } from "../settings/parts/parts.tsx";
import { Toggle } from "../settings/parts/saved.tsx";
import { forgetKept, useKept } from "./data/kept.ts";
import { explainCode } from "./data/problems.ts";
import { type AgentEntry, createChannel, useAll } from "./data/workspace.ts";
import { goTo, PROJECTS, placeOf } from "./places.ts";
import { Trail } from "./trail.tsx";

const FORM = "new-channel";

interface Draft {
  name: string;
  purpose: string;
  /** Everybody takes part, until the user takes somebody out. */
  without: readonly string[];
}

const EMPTY: Draft = { name: "", purpose: "", without: [] };

export function NewChannel() {
  const [draft, change] = useKept<Draft>(FORM, EMPTY);
  const { name, purpose, without } = draft;
  const everybody = [...useAll("agents").values()];
  const members = everybody.filter(
    ({ id, archived }) => !archived && !without.includes(id),
  );
  const create = async () => {
    const params = { name, purpose, agents: members.map(({ id }) => id) };
    const id = await createChannel(params);
    forgetKept(FORM);
    goTo(placeOf.channel(id));
  };
  return (
    <>
      <Trail parts={[{ name: "New channel" }]} />
      <Page
        title="New channel"
        lead="For projects that belong together. It gets a color and an icon, which you can change."
      >
        <CreateForm
          title="New channel"
          action="Add channel"
          create={create}
          check={() =>
            name.trim() === "" ? { name: explainCode("name_empty") } : {}
          }
          cancel={{ href: placeOf.home, onClick: () => forgetKept(FORM) }}
          fields={(problem) => (
            <>
              <TextField
                label="Name"
                value={name}
                onText={(name) => change({ name })}
                problem={problem("name")}
              />
              <TextField
                label="What it's for. Agents here read this. You can leave it empty."
                lines={3}
                value={purpose}
                onText={(purpose) => change({ purpose })}
                problem={problem("purpose")}
              />
              <WhoTakesPart
                everybody={everybody}
                members={members}
                set={(id, takesPart) =>
                  change({
                    without: takesPart
                      ? without.filter((each) => each !== id)
                      : [...without, id],
                  })
                }
              />
            </>
          )}
        />
      </Page>
    </>
  );
}

function WhoTakesPart({
  everybody,
  members,
  set,
}: {
  /** Also those who are archived. Where somebody is in it gives the color. */
  everybody: readonly AgentEntry[];
  members: readonly AgentEntry[];
  set: (id: string, takesPart: boolean) => void;
}) {
  const agents = everybody.filter(({ archived }) => !archived);
  const [first] = members;
  return (
    <fieldset className="plain who-takes-part">
      <legend className="label">Who takes part</legend>
      {agents.length === 0 ? (
        <div className="stack">
          <p className="note">
            There are no agents yet. You can make one now or later. What you
            typed here is kept.
          </p>
          <div className="buttons">
            <ButtonLink href={placeOf.newAgentFor([PROJECTS, "new-channel"])}>
              New agent
            </ButtonLink>
          </div>
        </div>
      ) : (
        <>
          <div className="rows">
            {agents.map((agent) => (
              <Toggle
                key={agent.id}
                before={
                  <Avatar
                    name={written(agent.name)}
                    place={everybody.indexOf(agent)}
                  />
                }
                name={<Name of={agent.name} />}
                note={`@${written(agent.handle)}`}
                on={members.includes(agent)}
                save={async (on) => set(agent.id, on)}
              />
            ))}
          </div>
          <p className="note" role="status">
            {first === undefined ? (
              "Nobody would answer here. Turn somebody on."
            ) : (
              <>
                <Name of={first.name} /> answers when you don't mention anyone.
                {members.length > 1 && " The others answer when you do."}
              </>
            )}
          </p>
        </>
      )}
    </fieldset>
  );
}
