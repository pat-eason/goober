// "Send 3 comments", above the text of a file, for whoever is at the end of a
// change and doesn't want to go to the drawer for it.

import type { Project, ProjectFolder } from "@goober/protocol";
import type { OpenFolder } from "../drawer/data/open.ts";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { isDraft, itemsOf } from "./data/items.ts";
import { useReviewList, useWritings } from "./data/reviews.ts";
import { askToSend } from "./send/asking.ts";
import { sendThem } from "./send/words.ts";

/** How many there are, and what sends them. Undefined while there are none. */
export function useSending(
  open: OpenFolder,
  project: Project,
  folder: ProjectFolder,
  session: string | undefined,
): { count: number; press: () => void } | undefined {
  const list = useReviewList(open);
  const writings = useWritings(open.id);
  const count = itemsOf(list?.comments ?? [], writings).filter(isDraft).length;
  if (count === 0) return undefined;
  return {
    count,
    press: () =>
      void askToSend({ project, folder, session }).catch((error) =>
        toast({ text: explain(error) }),
      ),
  };
}

export function SendButton({
  count,
  press,
}: {
  count: number;
  press: () => void;
}) {
  return (
    <Button aria-keyshortcuts="S" onClick={press}>
      {sendThem(count)}
      <span className="view-key" aria-hidden="true">
        S
      </span>
    </Button>
  );
}
