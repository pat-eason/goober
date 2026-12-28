// What somebody wants to know of a document before they read it.

import type { PlanDocument } from "@goober/protocol";
import { Writer } from "../../../decisions/answers.tsx";
import { WHY_THAT_MATTERS } from "../../../reading/words.ts";
import { momentOf } from "../../../tasks/when.ts";
import { counted } from "../../../workspaces/words.ts";
import { DOCUMENTS, markWords, sizeOf, versionOf } from "./words.ts";

export function Facts({
  of: { version, written_by, written_at, bytes, marks, waiting, state },
  hasSize = false,
}: {
  of: PlanDocument;
  /** In a list, where nobody sees how long it is. */
  hasSize?: boolean;
}) {
  const mark = markWords(marks);
  return (
    <p className="doc-facts">
      <span>
        {versionOf(version)} by <Writer of={written_by} first={false} />,{" "}
        {momentOf(written_at, Date.now())}
      </span>
      {hasSize && <span>{sizeOf(bytes)}</span>}
      {mark !== undefined && (
        <span data-mark="" title={WHY_THAT_MATTERS}>
          {mark}
        </span>
      )}
      {waiting > 0 && (
        <span data-waits="">
          {counted(waiting, "suggested change", "suggested changes")}
        </span>
      )}
      {state === "archived" && <span>{DOCUMENTS.inArchive}</span>}
    </p>
  );
}
