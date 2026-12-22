// Who takes part in a line of talk, and how full each of them is. It is in the
// header of a session and in that of a thread.

import type { Session } from "@goober/protocol";
import { Avatar } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { readingOf, useReadings } from "./data.ts";
import { Meter } from "./meter.tsx";
import "./context-meter.css";

export function Who({
  session: { id: session, agents: members, lead },
  thread,
  project,
}: {
  session: Session;
  /** A thread of the session. Without one it is the main line. */
  thread?: string | undefined;
  /** Where a new session can begin. Without it none is suggested. */
  project?: string | undefined;
}) {
  const agents = useAll("agents");
  const readings = useReadings({ session, thread });
  const places = [...agents.keys()];
  const isThread = thread !== undefined;
  return (
    <ul
      className="session-who"
      aria-label={isThread ? "Who takes part in this thread" : "Who takes part"}
    >
      {members.map((id) => {
        const agent = agents.get(id);
        const isThere = agent !== undefined && !agent.archived;
        const reading = isThere ? readingOf(readings, id) : undefined;
        const who = (
          <>
            <Avatar name={written(agent?.name)} place={places.indexOf(id)} />
            <Name of={agent?.name} />
          </>
        );
        return (
          <li
            key={id}
            data-archived={agent?.archived || undefined}
            // With little room only the picture is there.
            title={plainName(agent?.name)}
          >
            {reading ? (
              <Meter
                name={plainName(agent?.name)}
                reading={reading}
                where={isThread ? "in this thread" : "here"}
                project={project}
              >
                {who}
              </Meter>
            ) : (
              <span className="context-chip">
                {who}
                {agent?.archived && <span className="note">archived</span>}
                {/* Keeps the room for the number, so that nobody is moved. */}
                {isThere && readings === undefined && (
                  <span className="context-coming" aria-hidden="true" />
                )}
              </span>
            )}
            {id === lead && members.length > 1 && (
              <span className="unseen">, answers by default</span>
            )}
          </li>
        );
      })}
    </ul>
  );
}
