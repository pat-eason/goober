// All comments on a folder, below the files that have changed in it: how many can
// be sent, which ones wait, and which ones the tool has had. One button sends them.

import type {
  Project,
  ReviewInThread,
  ReviewList,
  ReviewSend,
} from "@goober/protocol";
import {
  type FocusEvent,
  type KeyboardEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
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
import { useRuns } from "../workarea/data/runs.ts";
import { type Item, isDraft, itemsOf, textOf } from "./data/items.ts";
import { markDone, useReviewList, useWritings } from "./data/reviews.ts";
import { askToSend } from "./send/asking.ts";
import { useToolNames } from "./send/recipient.ts";
import { showTerminal, showThread } from "./send/send.ts";
import { openIn, Waits } from "./send/waits.tsx";
import { LOOK, sendTo } from "./send/words.ts";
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

interface Group {
  name: string;
  items: readonly Item[];
  /** The run that got the last of them, when its terminal can be shown. */
  run?: string | undefined;
  /** The thread in which agents have the last of them. */
  thread?: ReviewInThread | undefined;
}

function useWhere(
  { sends }: ReviewList,
  items: readonly Item[],
): Pick<Group, "run" | "thread"> {
  const runs = useRuns();
  const ids = new Set(items.map(({ comment }) => comment?.send_id));
  const those = sends.filter(({ id }) => ids.has(id));
  const has = ({ run_id }: ReviewSend) => run_id !== null && runs.has(run_id);
  return {
    run: those.find(has)?.run_id ?? undefined,
    thread: those.find(({ thread }) => thread !== null)?.thread ?? undefined,
  };
}

/** Give the keys to the group with this row in it. */
function focusOn(id: string | undefined): void {
  const row = id === undefined ? null : document.getElementById(id);
  row?.closest<HTMLElement>("[role=listbox]")?.focus({ preventScroll: true });
  row?.scrollIntoView({ block: "nearest" });
}

/**
 * A comment goes from one group to another by itself, and its group with it when it
 * was the last one there. Whoever was in that goes on where the comment is now.
 */
function useKeptFocus(id: string | undefined) {
  const isIn = useRef(false);
  useLayoutEffect(() => {
    if (isIn.current && document.activeElement === document.body) focusOn(id);
  });
  return {
    onFocus: () => {
      isIn.current = true;
    },
    // It is still there while only the window has lost the focus.
    onBlur: ({ target }: FocusEvent) => {
      isIn.current = document.activeElement === target;
    },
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
  const where = useWhere(list, sent);
  const groups: Group[] = [
    { name: GROUPS.drafts, items: drafts },
    { name: GROUPS.waiting, items: waiting },
    { name: GROUPS.sent, items: sent, ...where },
    { name: GROUPS.done, items: showsDone ? done : [] },
  ].filter(({ items }) => items.length > 0);
  const shown = groups.flatMap(({ items }) => items);
  const at = Math.max(
    0,
    shown.findIndex(({ key }) => key === current),
  );
  const idOf = (item: Item | undefined) => item && `${uid}${item.key}`;
  const keptFocus = useKeptFocus(idOf(shown[at]));
  const waits = openIn(list);
  if (items.length === 0 && waits.length === 0) return null;
  const from = { project, folder, session };
  /** With the keys, which are for the group that it is in. */
  const goTo = (item: Item | undefined) => {
    setCurrent(item?.key);
    focusOn(idOf(item));
  };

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
    if (to !== undefined)
      goTo(shown[Math.max(0, Math.min(to, shown.length - 1))]);
    else if (event.key === "Enter" && item) show(item, true);
    else if (event.key === "d" && item?.comment && canBeDone(item)) {
      // It goes away from here, and the next one is what the keys are for.
      goTo(shown[at + 1] ?? shown[at - 1]);
      markDone(item.comment.id, true).catch(say);
    } else return;
    event.preventDefault();
  };
  const row = (item: Item) => {
    const send = list.sends.find(({ id }) => id === item.comment?.send_id);
    return (
      <Row
        key={item.key}
        id={idOf(item)}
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
  // Each group is a list of its own, so that a button can stand beside its name. For
  // the keys they are one.
  const group = ({ name, items, run, thread }: Group) => {
    const isCurrent = items.some((item) => item === shown[at]);
    return (
      <div key={name}>
        <div className="review-group">
          <p aria-hidden="true">
            {name} <span className="soft">{items.length}</span>
          </p>
          {run && (
            <Button weight="quiet" onClick={() => showTerminal(run)}>
              {LOOK.open}
            </Button>
          )}
          {thread && (
            <Button weight="quiet" onClick={() => showThread(thread)}>
              {LOOK.openThread}
            </Button>
          )}
        </div>
        <div
          role="listbox"
          tabIndex={isCurrent ? 0 : -1}
          aria-label={name}
          aria-describedby={`${uid}keys`}
          aria-activedescendant={isCurrent ? idOf(shown[at]) : undefined}
          onKeyDown={onKeyDown}
        >
          {items.map(row)}
        </div>
      </div>
    );
  };
  return (
    <section className="review-list" aria-label={LIST.title}>
      {shown.length > 0 && (
        <div className="review-rows" {...keptFocus}>
          <p id={`${uid}keys`} hidden>
            {LIST.keys}
          </p>
          {groups.map(group)}
        </div>
      )}
      {waits.map((send) => (
        <Waits
          key={send.id}
          who={nameFor(send)}
          {...{ send, list }}
          where={from}
        />
      ))}
      {(drafts.length > 0 || done.length > 0) && (
        <div className="review-acts">
          {drafts.length > 0 && (
            // Whoever has written some sends them before anything is committed.
            <Button
              weight="main"
              onClick={() => void askToSend(from).catch(say)}
            >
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

/** With what it takes to stand beside another one. */
const sentence = (words: string): string =>
  words.endsWith(".") ? words : `${words}.`;

function Row({
  id,
  item,
  state,
  isCurrent,
  press,
}: {
  id: string | undefined;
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
          {note && <strong>{state ? sentence(note) : note}</strong>}
          {note && state && " "}
          {note && state ? sentence(state) : state}
        </p>
      )}
    </div>
  );
}
