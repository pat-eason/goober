// After the words of a reply: the plan documents that the agent wrote in for it. The
// engine says so, and not the agent. This is what the reply was for, so each one is
// something to open, and leads to the document.

import type { Message, ReplyDocument } from "@goober/protocol";
import { Name } from "../../../identifiers/names.tsx";
import { placeOf } from "../../../nav/places.ts";
import { GoIcon } from "../../../settings/parts/parts.tsx";
import { KindIcon } from "../../kinds/icon.tsx";
import { WROTE, wroteIn } from "./words.ts";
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
  if (title === "purged") return <p className="doc-gone">{WROTE.gone}</p>;
  return (
    <a className="doc-card" href={placeOf.document(session, id)}>
      <KindIcon kind="file" />
      <span className="doc-card-title">
        <Name of={title} />
      </span>{" "}
      <span className="doc-card-what">{wroteIn(version)}</span>
      <GoIcon />
    </a>
  );
}
