// All comments on a folder, below the files that have changed in it: how many can
// be sent, which ones wait, and which ones the tool has had. One button sends them.

import type { Project, ReviewList } from "@goober/protocol";
import { type KeyboardEvent, useId, useMemo, useState } from "react";
import { Cut } from "../drawer/cut.tsx";
import type { OpenFolder } from "../drawer/data/open.ts";
import type { PartProps } from "../drawer/parts.ts";
import { openFile } from "../files/open.ts";
import { isPlain } from "../files/review.tsx";
import { marked } from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import { useOne } from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { unhidden } from "../shell/hidden.ts";
import { type Item, isDraft, itemsOf, textOf } from "./data/items.ts";
import { markDone, useReviewList, useWritings } from "./data/reviews.ts";
import { askToSend } from "./send/asking.ts";
import { useToolNames } from "./send/recipient.ts";
import { openIn, Waits } from "./send/waits.tsx";
import { sendTo } from "./send/words.ts";
import {
  doneCount,
  GROUPS,
  LIST,
  linesOf,
  noteOnLines,
  SOME_TOOL,
  stateOf,
} from "./words.ts";
import "./review.css";

interface Props {
  props: PartProps;
  open: OpenFolder;
  /** Those that have changed. A comment can be on any other one as well. */
  changed: ReadonlySet<string>;
}

export function CommentList(all: Props) {
  const project = useOne("projects", all.props.project);
  const list = useReviewList(all.open);
  if (project === undefined || list === undefined) return null;
  return <Known {...all} project={project} list={list} />;
}

const say = (error: unknown) => toast({ text: explain(error) });

const canBeDone = ({ comment }: Item): boolean =>
  comment?.state === "sent" || comment?.state === "answered";

/** As they are shown: what can be sent comes first. */
function sorted(items: readonly Item[]) {
  const drafts = items.filter(isDraft);
  const others = items.filter((it) => it.comment && !isDraft(it));
  const by = Map.groupBy(others, ({ comment }) => comment?.state);
  return {
    drafts,
    waiting: by.get("queued") ?? [],
    // First those that there is something new about.
    sent: [...(by.get("answered") ?? []), ...(by.get("sent") ?? [])],
    done: by.get("done") ?? [],
  };
}

function Known({
  props,
  open,
  changed,
  project,
  list,
}: Props & { project: Project; list: ReviewList }) {
  const { folder, area, session, choose } = props;
  const uid = useId();
  const writings = useWritings(open.id);
  const nameFor = useToolNames(project, folder);
  const items = useMemo(
    () => itemsOf(list.comments, writings),
    [list, writings],
  );
  const { drafts, waiting, sent, done } = sorted(items);
  const [showsDone, setShowsDone] = useState(false);
  const [current, setCurrent] = useState<string>();
  const shown = [...drafts, ...waiting, ...sent, ...(showsDone ? done : [])];
  const at = Math.max(
    0,
    shown.findIndex(({ key }) => key === current),
  );
  const waits = openIn(list);
  if (items.length === 0 && waits.length === 0) return null;
  const where = { project, folder, session };

  const show = ({ key, place }: Item, keyboard: boolean) => {
    setCurrent(key);
    choose({});
    const { path, side, end_line: number } = place;
    const view = changed.has(path) ? "diff" : "whole";
    const how = { keyboard, line: { side, number } };
    openFile(area, { session, folder: folder.id, path }, view, how)
      .then((ref) =>
        ref === undefined ? undefined : area.changeDrawer({ selection: ref }),
      )
      .catch(say);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (!isPlain(event)) return;
    const item = shown[at];
    const to = {
      ArrowDown: at + 1,
      ArrowUp: at - 1,
      Home: 0,
      End: shown.length - 1,
    }[event.key];
    if (to !== undefined) {
      const next = shown[Math.max(0, Math.min(to, shown.length - 1))];
      setCurrent(next?.key);
      if (next)
        document
          .getElementById(`${uid}${next.key}`)
          ?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter" && item) show(item, true);
    else if (event.key === "d" && item?.comment && canBeDone(item)) {
      // It goes away from here, and the next one is what the keys are for.
      setCurrent((shown[at + 1] ?? shown[at - 1])?.key);
      markDone(item.comment.id, true).catch(say);
    } else return;
    event.preventDefault();
  };
  const row = (item: Item) => {
    const send = list.sends.find(({ id }) => id === item.comment?.send_id);
    return (
      <Row
        key={item.key}
        id={`${uid}${item.key}`}
        item={item}
        // The names of the first two groups say it, and the box below them.
        state={
          item.comment && !isDraft(item) && item.comment.state !== "queued"
            ? stateOf(item.comment, send, nameFor(send))
            : undefined
        }
        isCurrent={shown[at] === item}
        press={() => show(item, false)}
      />
    );
  };
  const group = (name: string, items: readonly Item[]) =>
    items.length > 0 && (
      // biome-ignore lint/a11y/useSemanticElements: it is a group of a listbox.
      <div role="group" aria-label={name}>
        <p className="review-group" aria-hidden="true">
          {name} <span className="soft">{items.length}</span>
        </p>
        {items.map(row)}
      </div>
    );
  return (
    <section className="review-list" aria-label={LIST.title}>
      {shown.length > 0 && (
        <div
          className="review-rows"
          role="listbox"
          tabIndex={0}
          aria-label={LIST.keys}
          aria-activedescendant={shown[at] && `${uid}${shown[at].key}`}
          onKeyDown={onKeyDown}
        >
          {group(GROUPS.drafts, drafts)}
          {group(GROUPS.waiting, waiting)}
          {group(GROUPS.sent, sent)}
          {showsDone && group(GROUPS.done, done)}
        </div>
      )}
      {waits.map((send) => (
        <Waits key={send.id} who={nameFor(send)} {...{ send, list, where }} />
      ))}
      {(drafts.length > 0 || done.length > 0) && (
        <div className="review-acts">
          {drafts.length > 0 && (
            <Button onClick={() => void askToSend(where).catch(say)}>
              {sendTo(drafts.length, nameFor() ?? SOME_TOOL)}
            </Button>
          )}
          {done.length > 0 && (
            <button
              type="button"
              className="drawer-link"
              aria-expanded={showsDone}
              onClick={() => setShowsDone(!showsDone)}
            >
              {doneCount(done.length, showsDone)}
            </button>
          )}
        </div>
      )}
    </section>
  );
}

function Row({
  id,
  item,
  state,
  isCurrent,
  press,
}: {
  id: string;
  item: Item;
  /** Undefined for one that can be sent. */
  state: string | undefined;
  isCurrent: boolean;
  press: () => void;
}) {
  const { place, comment } = item;
  const name = place.path.slice(place.path.lastIndexOf("/") + 1);
  const note =
    comment && comment.state !== "done" ? noteOnLines(comment) : undefined;
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the list has the keys.
    // biome-ignore lint/a11y/useFocusableInteractive: the list has the focus.
    <div
      id={id}
      role="option"
      className="review-row"
      aria-selected={isCurrent}
      data-state={comment?.state ?? "draft"}
      onClick={press}
    >
      <p className="review-where">
        <span className="code" title={marked(place.path)}>
          <Cut of={name} tail={18} spoken />
        </span>
        <span>{linesOf(place)}</span>
      </p>
      <p className="review-text">{unhidden(textOf(item), "\t\n")}</p>
      {(state || note) && (
        <p className="review-state">
          {note && <strong>{state ? `${note}.` : note}</strong>}
          {note && state && " "}
          {note && state ? `${state}.` : state}
        </p>
      )}
    </div>
  );
}
