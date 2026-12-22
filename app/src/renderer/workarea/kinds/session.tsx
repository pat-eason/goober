// The tab of the session itself. It has a place in every layout of a session and
// is never closed. The conversation still has a page of its own, so this leads
// there.

import { beginning } from "../../identifiers/names.tsx";
import { readAll, useOne, watchThings } from "../../nav/data/workspace.ts";
import { placeOf } from "../../nav/places.ts";
import { ButtonLink } from "../../settings/parts/parts.tsx";
import { fullName, type PanelProps, registerKind } from "./kinds.ts";
import { ownName } from "./names.ts";
import { OpenTerminal } from "./terminal.tsx";

function Panel({ id, place, project, facts }: PanelProps) {
  const session = useOne("sessions", id ?? "");
  return (
    <div className="work-empty">
      <h2>
        <bdi>{fullName(facts)}</bdi>
      </h2>
      <p className="soft">
        {id === null
          ? "It begins with your first message. What you open here before that is there when you come back."
          : "The conversation has a page of its own. The terminals and coding agents of this session are here, beside this tab."}
      </p>
      <div className="work-ways">
        <OpenTerminal place={place} project={project} />
        {id === null ? (
          <ButtonLink href={placeOf.newSession(project)}>
            Write the first message
          </ButtonLink>
        ) : (
          session && (
            <ButtonLink href={placeOf.session(id)}>
              Open the conversation
            </ButtonLink>
          )
        )}
      </div>
    </div>
  );
}

registerKind({
  kind: "session",
  facts(id) {
    const session = readAll("sessions").get(id ?? "");
    const name =
      id === null
        ? "New session"
        : (ownName(session?.title) ??
          (beginning(session) || "Untitled session"));
    return { name, closes: "never" };
  },
  watch: watchThings,
  Panel,
  keep: true,
  stays: "This is the session itself, so its tab stays.",
});
