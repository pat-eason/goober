// The comments in the text of one file: each below its lines, the field in which
// somebody writes, and what a click on a line's number or a key does.

import type {
  CompareWith,
  Project,
  ProjectFolder,
  ReviewPlace,
} from "@goober/protocol";
import { useMemo } from "react";
import type { OpenFolder } from "../drawer/data/open.ts";
import type { Row } from "../files/data/lines.ts";
import type { Picked } from "../files/data/picked.ts";
import type { Comments } from "../files/text.tsx";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { CommentCard } from "./card.tsx";
import { type Item, itemsOf, linesNow, placeIn } from "./data/items.ts";
import { isSame } from "./data/pad.ts";
import { markDone, pad, useReviewList, useWritings } from "./data/reviews.ts";
import { CommentField } from "./field.tsx";
import { useToolNames } from "./send/recipient.ts";
import "./review.css";

interface About {
  open: OpenFolder;
  folder: ProjectFolder;
  project: Project;
  path: string;
  /** What it is called in the commit, if that is something else. */
  before: string | null;
  /** What it is compared with. Undefined for a whole file. */
  compare: CompareWith | undefined;
  rows: readonly Row[];
  /** What its lines say is kept nowhere. */
  isSecret: boolean;
  /** Give the keyboard back to the text. */
  back: () => void;
}

export function useComments(about: About): Comments {
  const { open, folder, project, path, before, compare, rows } = about;
  const { isSecret, back } = about;
  const list = useReviewList(open);
  const writings = useWritings(open.id);
  const nameFor = useToolNames(project, folder);
  const items = useMemo(
    () =>
      itemsOf(list?.comments ?? [], writings).filter(
        ({ place }) => place.path === path,
      ),
    [list, writings, path],
  );
  const placed = useMemo(
    () =>
      items
        .map((item) => ({ item, ...placeIn({ rows, compare }, item) }))
        .sort((a, b) => a.after - b.after),
    [items, rows, compare],
  );
  const blocks = placed.map(({ item, after, about }) => {
    const { key, comment, writing } = item;
    const send = list?.sends.find(({ id }) => id === comment?.send_id);
    const isOpen = writing?.isOpen === true;
    return {
      key,
      after,
      about,
      isOpen,
      node: isOpen ? (
        <CommentField writing={writing} back={back} />
      ) : (
        <CommentCard
          item={item}
          folder={open.id}
          send={send}
          tool={nameFor(send)}
          followUp={() => followUp(item)}
          back={back}
        />
      ),
    };
  });

  const writeAbout = (place: ReviewPlace, quote: string | null) => {
    // Whoever comes back to lines that they have written about goes on with that.
    const there = items.find(
      (it) => it.comment?.state === "draft" && isSame(it.place, place),
    )?.comment;
    if (there) pad.edit(open.id, there);
    else pad.begin(open.id, place, quote);
  };
  const write = ({ side, start, end, quote }: Picked, text = "") => {
    writeAbout(
      {
        path,
        side,
        start_line: start,
        end_line: end,
        ...(before !== null && { old_path: before }),
        ...(compare !== undefined && { compare }),
      },
      isSecret ? null : quote,
    );
    const it = pad.open();
    if (it) pad.type(it.key, it.text + text);
  };
  /** About the same lines as they are now, or as they were if they are gone. */
  const followUp = (item: Item) => {
    const now = linesNow({ rows, compare }, item.place);
    if (now) write(now);
    else writeAbout(item.place, item.comment?.quote ?? null);
  };
  const done = (keys: readonly string[]) => {
    for (const { key, comment } of items)
      if (
        keys.includes(key) &&
        (comment?.state === "sent" || comment?.state === "answered")
      )
        markDone(comment.id, true).catch((error) =>
          toast({ text: explain(error) }),
        );
  };
  return { blocks, write, done };
}
