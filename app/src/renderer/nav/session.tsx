// A session: what it is about, who takes part, and whether it is open.

import type { Project, Session } from "@goober/protocol";
import { Avatar, ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { useLimitsFirst } from "../settings/limits-first.ts";
import { PutAwayRow } from "../settings/parts/archive-row.tsx";
import { Page, Section } from "../settings/parts/parts.tsx";
import { SavedText } from "../settings/parts/saved.tsx";
import { renameSession, setSessionState, useAll } from "./data/workspace.ts";

export function SessionPage({
  session: { id, title, state, agents: members, lead },
  project,
}: {
  session: Session;
  project: Project;
}) {
  // Whoever opens it wants to talk to somebody. A closed one is only to read.
  useLimitsFirst(state === "open");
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
    >
      <SavedText
        label="What it's about"
        value={written(title)}
        save={(title) => renameSession(id, title)}
      />
      <Section title="Who takes part">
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
    </Page>
  );
}
