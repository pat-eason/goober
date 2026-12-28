// Everything in the folder of the project, as a tree. A folder is read when it is
// opened, and again when something changes while it is.

import type { FileEntry, FileMark } from "@goober/protocol";
import {
  type CSSProperties,
  type KeyboardEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
} from "react";
import { marked } from "../identifiers/names.tsx";
import { FolderIcon } from "../nav/icons.tsx";
import { DownIcon } from "../shell/icons.tsx";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { Cut } from "./cut.tsx";
import { finderOf, isAsked, useFinding } from "./data/find.ts";
import { type OpenFolder, useLooks, useOpenFolder } from "./data/open.ts";
import {
  type EntryRow,
  foldersShown,
  isEntry,
  leftOut,
  rowBy,
  rowsOf,
  type TreeRow,
} from "./data/tree.ts";
import { changeTree, showInTree, useTreeView } from "./data/view.ts";
import { FindField, Found } from "./find.tsx";
import { goodIn, Nothing, NotWatching, Trouble } from "./notes.tsx";
import { openingIn, selectedIn, useInFront } from "./opening.ts";
import { type PartProps, registerDrawerPart } from "./parts.ts";
import { InRow, type RowProps, Rows } from "./rows.tsx";
import { SECRETS } from "./words.ts";

/** Milliseconds in which another letter goes on with the same word. */
const WORD_MS = 700;

const keyOf = ({ key }: TreeRow): string => key;

function Files(props: PartProps) {
  const { id } = props.folder;
  const files = useOpenFolder(id);
  const finder = finderOf(id);
  const below = useRef<HTMLDivElement>(null);
  return (
    <>
      <FindField finder={finder} folder={id} below={below} />
      <div ref={below} className="files-below">
        {isAsked(useFinding(finder)) ? (
          <Found {...props} finder={finder} files={files} />
        ) : (
          <Tree {...props} files={files} />
        )}
      </div>
    </>
  );
}

function Tree({ files, ...props }: PartProps & { files: OpenFolder }) {
  const { folder, drawer } = props;
  const { id } = folder;
  const uid = useId();
  // The file that was opened last from here is on display again, wherever it is.
  // Each session has its own, and the rest of the tree is the same in all.
  const selected = selectedIn(drawer, id);
  const inFront = useInFront(props);
  // biome-ignore lint/correctness/useExhaustiveDependencies: only when it opens.
  useLayoutEffect(() => {
    if (selected !== undefined) showInTree(id, selected);
  }, []);
  const { open, ignored, current } = useTreeView(id);
  const shown = useMemo(() => foldersShown(open), [open]);
  const looks = useMemo(
    () => shown.map((path) => files.list(path, ignored)),
    [files, shown, ignored],
  );
  const all = useLooks(looks);
  const seen = useMemo(
    () =>
      new Map(
        shown.map((path, at) => {
          const now = all[at] ?? NONE;
          // Until there is an answer with the other choice, nothing jumps.
          const answer =
            now.answer === undefined && now.problem === undefined
              ? files.list(path, !ignored).seen().answer
              : goodIn(now);
          return [path, { ...now, answer }];
        }),
      ),
    [files, shown, all, ignored],
  );
  const rows = useMemo(() => rowsOf(seen, open), [seen, open]);
  const typed = useRef({ text: "", at: 0 });

  const top = seen.get("") ?? NONE;
  const list = top.answer;
  const isUnsure = [...seen.values()].some(
    ({ answer }) => answer?.marks === "unknown",
  );
  const trouble = top.problem !== undefined && (
    <Trouble
      folder={folder}
      problem={top.problem}
      isOld={list !== undefined}
      again={() => {
        for (const look of looks) look.again();
      }}
    />
  );
  if (list === undefined)
    return trouble || (top.isSlow && <Nothing title="Looking at the files…" />);

  const setCurrent = (current: string) => changeTree(id, { current });
  const setOpen = (path: string, isOpen: boolean) => {
    const next = new Set(open);
    if (isOpen) next.add(path);
    else next.delete(path);
    changeTree(id, { open: next });
  };
  const file = openingIn(props, "whole");
  const choose = (row: TreeRow, how: keyof typeof file = "look") => {
    setCurrent(row.key);
    if (!isEntry(row)) return;
    if (row.isOpen !== undefined) setOpen(row.path, !row.isOpen);
    else file[how](row.path);
  };

  const onKey = (row: TreeRow, event: KeyboardEvent) => {
    const { key } = event;
    const isFolder = isEntry(row) && row.isOpen !== undefined;
    if (key === "Enter" || key === " ") {
      choose(row, key === "Enter" ? "enter" : "look");
      return true;
    }
    if (key === "ArrowRight") {
      if (!isFolder) return true;
      if (!row.isOpen) setOpen(row.path, true);
      return rows.find(({ inside }) => inside === row.path)?.key ?? true;
    }
    if (key === "ArrowLeft") {
      if (isFolder && row.isOpen) setOpen(row.path, false);
      else if (row.inside !== "") return row.inside;
      return true;
    }
    if (key.length !== 1) return false;
    const { text, at } = typed.current;
    const isNext = event.timeStamp - at < WORD_MS;
    typed.current = {
      text: isNext ? text + key : key,
      at: event.timeStamp,
    };
    return rowBy(typed.current.text, rows, rows.indexOf(row))?.key ?? true;
  };

  return (
    <>
      {list.marks !== "none" && (
        <div className="files-top">
          <label htmlFor={`${uid}ignored`}>
            <input
              type="checkbox"
              id={`${uid}ignored`}
              checked={ignored}
              onChange={({ target }) =>
                changeTree(id, { ignored: target.checked })
              }
            />
            Show files that git ignores
          </label>
          {top.isSlow && <span className="soft">Looking again…</span>}
        </div>
      )}
      {trouble}
      {isUnsure && (
        <p className="drawer-note drawer-note-quiet" role="status">
          Git couldn't say what has changed here. So nothing is marked, and
          files that git ignores are in the list too.
        </p>
      )}
      {rows.length === 0 ? (
        <Nothing
          title={
            list.ignored + list.unnamed > 0
              ? leftOut(list).join(". ")
              : "This folder is empty"
          }
        >
          <p>
            When you or an agent makes a file in this folder, it shows up here.
          </p>
        </Nothing>
      ) : (
        <Rows
          items={rows}
          keyOf={keyOf}
          current={current}
          setCurrent={setCurrent}
          onKey={onKey}
          role="tree"
          label="Files"
          draw={(row, isCurrent, props) =>
            isEntry(row) ? (
              <Entry
                row={row}
                isCurrent={isCurrent}
                isInFront={row.path === inFront}
                props={props}
                choose={() => choose(row)}
                keep={() => row.isOpen === undefined && choose(row, "keep")}
              />
            ) : (
              // biome-ignore lint/a11y/useFocusableInteractive: the tree has the focus.
              <div
                id={props.id}
                role="treeitem"
                className="file file-note"
                aria-level={row.depth + 1}
                aria-selected={isCurrent}
                style={indentOf(row)}
                title={row.note}
              >
                {row.note}
              </div>
            )
          }
        />
      )}
      {rows.length > 0 &&
        leftOut(list).map((note) => (
          <p key={note} className="drawer-foot">
            {note}.
          </p>
        ))}
      <NotWatching folder={files} />
      {list.marks === "known" && (
        <p className="drawer-foot">Marks are for what isn't committed yet.</p>
      )}
    </>
  );
}

const NONE = { answer: undefined, problem: undefined, isSlow: false };

const indentOf = ({ depth }: TreeRow) =>
  ({ "--depth": depth }) as CSSProperties;

const MARKS: Readonly<Record<FileMark, string>> = {
  changed: "Changed",
  added: "Added",
  untracked: "New",
  ignored: "Ignored",
};

/** In words what the icon of it says. A folder and a file are what they are. */
const KINDS: Partial<Record<FileEntry["kind"], string>> = {
  link: "Link",
  other: "Not a file",
};

function Entry({
  row,
  isCurrent,
  isInFront,
  props: { id },
  choose,
  keep,
}: {
  row: EntryRow;
  isCurrent: boolean;
  isInFront: boolean;
  props: RowProps;
  choose: () => void;
  keep: () => void;
}) {
  const { entry, isOpen, at, of } = row;
  const { name, kind, mark, secrets_hint } = entry;
  // Of a folder that git doesn't know, all of it is new.
  const isInside = kind === "folder" && mark === "changed";
  const word = mark && (isInside ? "Something in it has changed" : MARKS[mark]);
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the tree has the keys.
    // biome-ignore lint/a11y/useFocusableInteractive: the tree has the focus.
    <div
      id={id}
      role="treeitem"
      className="file"
      aria-level={row.depth + 1}
      aria-posinset={at}
      aria-setsize={of}
      aria-expanded={isOpen}
      aria-selected={isCurrent}
      aria-current={isInFront || undefined}
      data-mark={mark ?? undefined}
      style={indentOf(row)}
      onClick={choose}
      onDoubleClick={keep}
    >
      <InRow said={[marked(name), KINDS[kind], secrets_hint && SECRETS, word]}>
        <span className="file-open">
          {isOpen !== undefined && <DownIcon />}
        </span>
        {kind === "folder" ? <FolderIcon /> : <KindIcon kind="file" />}
        <span className="file-name code">
          <Cut of={name} />
        </span>
        {KINDS[kind] && <span className="file-word">{KINDS[kind]}</span>}
        {secrets_hint && (
          <span className="file-secrets" title={SECRETS}>
            {SECRETS}
          </span>
        )}
        {mark && (
          <span className="file-mark" title={word ?? undefined}>
            {!isInside && MARKS[mark]}
            {mark !== "ignored" && <span className="file-dot" />}
          </span>
        )}
      </InRow>
    </div>
  );
}

registerDrawerPart({
  id: "files",
  label: "Files",
  Icon: FolderIcon,
  Panel: Files,
  followsFolder: true,
});
