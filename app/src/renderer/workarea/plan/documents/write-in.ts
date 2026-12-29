// The way from anywhere to writing in a document, such as from the page that says what
// a coding tool would get of it.

import { showView, viewOfDocument } from "../view.ts";
import { copyOf, papers, readAnew, textNow } from "./data/documents.ts";
import { goOnAt } from "./place.ts";

/** On all of the tab of this plan, with the keyboard in its text. */
export async function writeIn(session: string, id: string): Promise<void> {
  await readAnew(id);
  const known = textNow(id);
  if (known !== undefined && known.document.state === "active") {
    goOnAt({ id, line: 0, below: 0 });
    papers.begin(id, known.document.plan_session_id ?? "", copyOf(known));
  }
  // When it is gone or in the archive, that is what it says there.
  showView(session, viewOfDocument(id));
}
