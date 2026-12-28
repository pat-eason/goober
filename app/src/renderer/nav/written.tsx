// The mark of a session in which the user has written something and not sent it. It is
// in the place of the other marks at the end of the row, and those come first.

import { useIsWritten } from "../chat/data/talk.ts";
import { PencilIcon } from "../shell/icons.tsx";

/** Not where the text is in front of the user anyway: `open`. */
export function WrittenMark({
  session,
  open,
}: {
  session: string;
  open: boolean;
}) {
  if (!useIsWritten(session) || open) return null;
  return (
    <span className="row-state tree-written" title="Not sent yet">
      <PencilIcon />
      <span className="unseen">, with a message that is not sent yet</span>
    </span>
  );
}
