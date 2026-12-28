// One document on all of the plan's tab. It is where a link to it leads, from the
// conversation, from the search and from the list of several.

import type { Project, Session } from "@goober/protocol";
import { useAll } from "../../../nav/data/workspace.ts";
import { BackIcon } from "../everything.tsx";
import { useDocument } from "./data/documents.ts";
import { keepKeyboard } from "./keyboard.ts";
import { Document } from "./reading.tsx";
import { DOCUMENTS } from "./words.ts";
import "./documents.css";

export function OpenedDocument({
  id,
  session,
  project,
  back,
}: {
  id: string;
  session: Session;
  project: Project;
  back: () => void;
}) {
  const known = useDocument(id);
  const plan =
    typeof known === "object" ? known.document.plan_session_id : session.id;
  const owner = useAll("sessions").get(plan ?? "");
  const isOpen =
    project.state === "open" && (plan === null || owner?.state === "open");
  return (
    <div ref={keepKeyboard} className="docs" tabIndex={-1}>
      <button type="button" className="plan-link plan-back" onClick={back}>
        <BackIcon />
        <span>{DOCUMENTS.back}</span>
      </button>
      <Document
        id={id}
        session={session}
        project={project}
        isOpen={isOpen}
        heading="h2"
      />
    </div>
  );
}
