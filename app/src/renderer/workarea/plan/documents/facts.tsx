// What somebody wants to know of a document before they read it.

import type { PlanDocument } from "@goober/protocol";
import { Writer } from "../../../decisions/answers.tsx";
import { WHY_THAT_MATTERS } from "../../../reading/words.ts";
import { momentOf } from "../../../tasks/when.ts";
import { counted } from "../../../workspaces/words.ts";
import { DOCUMENTS, markWords, PLACE, sizeOf, versionOf } from "./words.ts";

export function Facts({
  of: { version, written_by, written_at, bytes, marks, waiting, seen, state },
  hasSize = false,
  isArchive = false,
  goTo,
}: {
  of: PlanDocument;
  /** In a list, where nobody sees how long it is, or what is new in it. */
  hasSize?: boolean;
  /** Where all of them are in the archive, that stands above them. */
  isArchive?: boolean;
  /** Beside its text: to what is new in it, and to what waits. */
  goTo?: { news: (() => void) | undefined; waiting: () => void };
}) {
  const mark = markWords(marks);
  const suggested = counted(waiting, "suggested change", "suggested changes");
  const isNews = version > (seen ?? 0) && written_by.kind !== "user";
  return (
    <p className="doc-facts dotted">
      <span>
        {versionOf(version)} by <Writer of={written_by} first={false} />,{" "}
        {momentOf(written_at, Date.now())}
      </span>
      {hasSize && <span>{sizeOf(bytes)}</span>}
      {hasSize && isNews && (
        <span data-news="">
          {seen === null ? DOCUMENTS.isNew : DOCUMENTS.hasNews}
        </span>
      )}
      {mark !== undefined && (
        <span data-mark="" title={WHY_THAT_MATTERS}>
          {mark}
        </span>
      )}
      {goTo?.news && (
        <span>
          <button type="button" className="plan-link" onClick={goTo.news}>
            {DOCUMENTS.whatIsNew}
          </button>
        </span>
      )}
      {waiting > 0 && (
        <span data-waits="">
          {goTo ? (
            <button type="button" className="plan-link" onClick={goTo.waiting}>
              {suggested}
            </button>
          ) : (
            suggested
          )}
        </span>
      )}
      {state === "archived" && !isArchive && <span>{PLACE.archived}</span>}
    </p>
  );
}
