// Under a message: which plan documents an agent wrote in for it. The engine says so,
// and not the agent. It is one quiet line, and leads to the document.

import type { Message, ReplyDocument } from "@goober/protocol";
import { Name } from "../../../identifiers/names.tsx";
import { placeOf } from "../../../nav/places.ts";
import { WROTE } from "./words.ts";
import "./documents.css";

export function WroteLine({
  message: { session_id, documents = [] },
}: {
  message: Message;
}) {
  if (documents.length === 0) return null;
  return (
    <ul className="doc-wrote">
      {documents.map((document) => (
        <li key={document.id}>
          <Line of={document} session={session_id} />
        </li>
      ))}
    </ul>
  );
}

function Line({
  of: { id, title, version },
  session,
}: {
  of: ReplyDocument;
  session: string;
}) {
  const what = version === null ? WROTE.suggested : WROTE.wrote;
  return (
    <>
      {what}{" "}
      {title === "purged" ? (
        WROTE.gone
      ) : (
        <a className="doc-link" href={placeOf.document(session, id)}>
          <Name of={title} />
        </a>
      )}
      {version !== null && ` (version ${version})`}
    </>
  );
}
