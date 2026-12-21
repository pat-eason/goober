// Everything about one session apart from what is said in it.

import type { Project, Session } from "@goober/protocol";
import { PurgeSession } from "../chat/purge.tsx";
import { Avatar, ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import {
  renameSession,
  setSessionState,
  useAll,
} from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { PutAwayRow } from "./parts/archive-row.tsx";
import { ButtonLink, Page, Section } from "./parts/parts.tsx";
import { SavedText } from "./parts/saved.tsx";

export function SessionSettings({
  session: { id, title, state, agents: members, lead },
  project,
}: {
  session: Session;
  project: Project;
}) {
  const agents = useAll("agents");
  const places = [...agents.keys()];
  const name = plainName(title, "Untitled session");
  return (
    <Page
      title={<Name of={title} none="Untitled session" />}
      lead={
        <span className="marked">
          <ProjectMark color={project.color} icon={project.icon} />
          <Name of={project.name} />
          {state !== "open" && <span>(closed)</span>}
        </span>
      }
      end={<ButtonLink href={placeOf.session(id)}>Open session</ButtonLink>}
    >
      <SavedText
        label="What it's about"
        value={written(title)}
        save={(title) => renameSession(id, title)}
      />
      <Section
        title="Who takes part"
        note="Add an agent from the session. Whoever joins reads everything said there so far."
      >
        <ul className="who">
          {members.map((member) => {
            const agent = agents.get(member);
            return (
              <li key={member}>
                <Avatar
                  name={written(agent?.name)}
                  place={places.indexOf(member)}
                />
                <span>
                  <Name of={agent?.name} />
                  {member === lead && (
                    <span className="note"> answers by default</span>
                  )}
                  {agent?.archived && <span className="note"> archived</span>}
                </span>
              </li>
            );
          })}
        </ul>
      </Section>
      <div>
        <PutAwayRow
          away={state !== "open"}
          labels={[
            { name: "Close this session", button: "Close" },
            { name: "Open this session again", button: "Open again" },
          ]}
          notes={[
            "Takes it out of the sidebar. Everything said in it stays.",
            project.state === "open"
              ? "It goes on with the same agents."
              : "The project is closed. Open the project again first.",
          ]}
          said={[`${name} is closed.`, `${name} is open again.`]}
          set={(away) => setSessionState(id, away ? "closed" : "open")}
        />
        <PurgeSession id={id} name={name} />
      </div>
    </Page>
  );
}
