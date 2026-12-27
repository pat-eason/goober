// What has changed in the folder of the project, compared with a commit.

import type {
  ChangedFile,
  ChangeList,
  CompareWith,
  ViewedMark,
} from "@goober/protocol";
import { type KeyboardEvent, useEffect, useId, useMemo, useState } from "react";
import { marked } from "../identifiers/names.tsx";
import { explain, hasCode } from "../nav/data/problems.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { Icon } from "../shell/icons.tsx";
import { counted } from "../workspaces/words.ts";
import { Cut } from "./cut.tsx";
import {
  type ChangesSeen,
  canBeViewed,
  type Summary,
  setViewed,
  summaryOf,
  viewedIn,
} from "./data/changes.ts";
import { useLook, useOpenFolder } from "./data/open.ts";
import { changeTree, compareIn, hasStart } from "./data/view.ts";
import { goodIn, Nothing, NotWatching, Trouble } from "./notes.tsx";
import { type Opening, openingIn, selectedIn, useInFront } from "./opening.ts";
import { type MarkProps, type PartProps, registerDrawerPart } from "./parts.ts";
import { InRow, type RowProps, Rows } from "./rows.tsx";
import { COMPARED_WITH, RENAMED_FROM, wordsFor } from "./words.ts";

const ChangesIcon = () => (
  <Icon>
    <path d="M8 2.500v6.500M4.800 5.700h6.400M4.800 12.800h6.400" />
  </Icon>
);

const TickIcon = () => (
  <Icon>
    <path strokeWidth={2} d="M4 8.300l2.800 2.800L12 5.300" />
  </Icon>
);

/** As many characters as git shows of a commit. */
const SHORT_ID = 7;
/** What was changed for one thing often begins alike and ends the same way. */
const NAME_TAIL = 18;

const keyOf = ({ path }: ChangedFile): string => path;

function useChanges({ folder, drawer }: MarkProps) {
  const open = useOpenFolder(folder.id);
  const compare = compareIn(folder, drawer);
  const look = open.changes(compare);
  return { open, compare, look, seen: useLook(look) };
}

/** How many files have changed, where another part is on display as well. */
function ChangesMark(props: MarkProps) {
  const list = goodIn(useChanges(props).seen)?.list;
  const count = list ? summaryOf(list).count : 0;
  if (count === 0) return null;
  return (
    <span className="drawer-count">
      {count.toLocaleString("en")}
      <span className="unseen"> changed</span>
    </span>
  );
}

function Changes(props: PartProps) {
  const { folder, drawer, choose, instead } = props;
  const { open, compare, look, seen } = useChanges(props);
  const inFront = useInFront(props);
  const { problem, isSlow } = seen;
  const hasNone = hasCode(problem, "diff_unavailable");
  useEffect(() => {
    if (hasNone) instead?.("files");
  }, [hasNone, instead]);

  const picker = (id: string | null) => (
    <Picker
      hasStart={hasStart(folder)}
      compare={compare}
      commit={id}
      choose={(compare) => choose({ compare })}
    />
  );

  if (hasNone)
    return (
      <Nothing title="No git repository">
        <p>
          Goober asks git what has changed, and this folder isn't in a git
          repository.
        </p>
        <button
          type="button"
          className="drawer-link"
          onClick={() => choose({ part: "files" })}
        >
          Look at the files
        </button>
      </Nothing>
    );
  const answer = goodIn(seen);
  const trouble = problem !== undefined && (
    <Trouble
      folder={folder}
      problem={problem}
      isOld={answer !== undefined}
      again={() => look.again()}
    />
  );
  if (answer === undefined)
    return (
      <>
        {trouble && hasStart(folder) && (
          <div className="changes-top">{picker(null)}</div>
        )}
        {trouble || (isSlow && <Nothing title="Looking for changes…" />)}
      </>
    );
  return (
    <>
      <List
        id={folder.id}
        seen={answer}
        isSlow={isSlow}
        picker={picker(answer.list.compared_with)}
        selected={selectedIn(drawer, folder.id)}
        inFront={inFront}
        opening={openingIn(props, "diff")}
        setViewed={(file, viewed) =>
          setViewed(folder.id, compare, look, file, viewed)
        }
      >
        {trouble}
      </List>
      <NotWatching folder={open} />
      <p className="drawer-foot">
        Files that git ignores aren't listed.{" "}
        <button
          type="button"
          className="drawer-link"
          onClick={() => {
            changeTree(folder.id, { ignored: true });
            choose({ part: "files" });
          }}
        >
          Show them in Files
        </button>
      </p>
    </>
  );
}

function Picker({
  hasStart,
  compare,
  commit,
  choose,
}: {
  hasStart: boolean;
  compare: CompareWith;
  /** Null when nobody knows, or when there is none. */
  commit: string | null;
  choose: (compare: CompareWith) => void;
}) {
  const id = useId();
  return (
    <p className="changes-with">
      <label htmlFor={id}>Compared with</label>
      {hasStart ? (
        <select
          id={id}
          className="changes-picker"
          value={compare}
          onChange={({ target }) => choose(target.value as CompareWith)}
        >
          {Object.entries(COMPARED_WITH).map(([value, name]) => (
            <option key={value} value={value}>
              {name}
            </option>
          ))}
        </select>
      ) : (
        <span id={id}>{COMPARED_WITH[compare]}</span>
      )}
      {commit !== null && (
        <span className="code soft" title={`Commit ${commit}`}>
          <span className="unseen">, commit </span>
          {commit.slice(0, SHORT_ID)}
        </span>
      )}
    </p>
  );
}

/** Everything that the list leaves out, or can't be sure of. */
function notesOn(list: ChangeList, summary: Summary): string[] {
  const { files, hidden, count } = summary;
  const notes: string[] = [];
  const cut = count - files.length - list.unnamed;
  if (list.compared_with === null)
    notes.push("There is no commit yet, so every file is new.");
  if (cut > 0)
    notes.push(
      `Only the first ${files.length.toLocaleString("en")} are listed.`,
    );
  if (list.untracked_unknown)
    notes.push(
      "Looking for new files took too long, so some of those can be missing here.",
    );
  if (list.unnamed > 0)
    notes.push(
      `${counted(list.unnamed, "file isn't", "files aren't")} listed, because the name isn't text.`,
    );
  if (!list.complete && notes.length === 0)
    notes.push(
      "There is more than Goober can read from git, so files can be missing here.",
    );
  if (hidden.length > 0)
    notes.push(
      `${counted(hidden.length, "more file is", "more files are")} hidden from git, so git doesn't say whether anything in there has changed. You find them at the end.`,
    );
  if (list.absent > 0)
    notes.push(
      `${counted(list.absent, "file", "files")} of the commit ${list.absent === 1 ? "is" : "are"} left out of this folder on purpose, as git was told to.`,
    );
  if (list.filters_off)
    notes.push(
      "This repository has filters for its files, such as Git LFS, and Goober doesn't run them. So a file can be listed although nothing in it has changed.",
    );
  return notes;
}

function titleOf({ count, isAtLeast }: Summary, isComplete: boolean): string {
  if (count > 0)
    return `${isAtLeast ? "At least " : ""}${counted(count, "file", "files")} changed`;
  return isComplete
    ? "Nothing has changed"
    : "Goober can't say what has changed";
}

function List({
  id,
  seen,
  isSlow,
  picker,
  selected,
  inFront,
  opening,
  setViewed,
  children,
}: {
  id: string;
  seen: ChangesSeen;
  isSlow: boolean;
  picker: React.ReactNode;
  /** The path of the file that was opened last. */
  selected: string | undefined;
  inFront: string | undefined;
  opening: Opening;
  setViewed: (file: ChangedFile, viewed: boolean) => Promise<void>;
  children: React.ReactNode;
}) {
  const { list, marks } = seen;
  const summary = useMemo(() => summaryOf(list), [list]);
  const { files, hidden, added, removed, uncounted } = summary;
  const all = useMemo(() => [...files, ...hidden], [files, hidden]);
  const views = marks && viewedIn(summary, marks);
  const [current, setCurrent] = useState(selected);
  // What the user has just ticked, until the engine has it.
  const [ticked, setTicked] = useState<ReadonlyMap<string, boolean>>(new Map());

  const tick = async (file: ChangedFile) => {
    const { path } = file;
    if (ticked.has(path) || !canBeViewed(file)) return;
    const isViewed = marks?.get(path) !== "viewed";
    setTicked((now) => new Map(now).set(path, isViewed));
    try {
      await setViewed(file, isViewed);
      announce(isViewed ? "Viewed" : "Not viewed");
    } catch (error) {
      const still = isViewed ? "Not marked as viewed." : "Still marked.";
      toast({ text: `${still} ${explain(error)}` });
    }
    setTicked((now) => {
      const next = new Map(now);
      next.delete(path);
      return next;
    });
  };
  const markOf = (path: string): ViewedMark | null | undefined => {
    const now = ticked.get(path);
    if (now !== undefined) return now ? "viewed" : null;
    return marks === undefined ? "unknown" : marks.get(path);
  };

  const choose = ({ path }: ChangedFile, how: keyof Opening) => {
    setCurrent(path);
    opening[how](path);
  };
  const onKey = (file: ChangedFile, event: KeyboardEvent) => {
    if (event.key === "Enter") choose(file, "enter");
    else if (event.key === " ") void tick(file);
    else return false;
    return true;
  };
  const isEmpty = all.length === 0 && list.complete;
  return (
    <>
      <div className="changes-top">
        <p className="changes-sum">
          <strong>{titleOf(summary, list.complete)}</strong>
          {added + removed > 0 && (
            <Lines
              added={added}
              removed={removed}
              title={
                uncounted > 0
                  ? `Without ${counted(uncounted, "file", "files")} whose lines git didn't count`
                  : undefined
              }
            />
          )}
          {isSlow && <span className="soft">Looking again…</span>}
        </p>
        {picker}
        {views && views.of > 0 && (
          <p className="soft">
            {views.viewed.toLocaleString("en")} of{" "}
            {views.of.toLocaleString("en")} viewed
          </p>
        )}
        {notesOn(list, summary).map((note) => (
          <p key={note} className="changes-note">
            {note}
          </p>
        ))}
      </div>
      {children}
      {isEmpty ? (
        <div className="drawer-nothing">
          <p>
            When you or an agent changes a file in this folder, it shows up
            here.
          </p>
        </div>
      ) : (
        <Rows
          key={id}
          items={all}
          keyOf={keyOf}
          current={current}
          setCurrent={setCurrent}
          onKey={onKey}
          role="listbox"
          label="Changed files. Return opens one, and Space marks it as viewed."
          draw={(file, isCurrent, props) => (
            <Change
              file={file}
              mark={markOf(file.path)}
              isCurrent={isCurrent}
              isInFront={file.path === inFront}
              row={props}
              choose={(how) => choose(file, how)}
              tick={() => {
                setCurrent(file.path);
                void tick(file);
              }}
            />
          )}
        />
      )}
    </>
  );
}

function Lines({
  added,
  removed,
  title,
}: {
  added: number;
  removed: number;
  title?: string | undefined;
}) {
  return (
    <span className="lines code" title={title}>
      {added > 0 && (
        <span className="lines-added">+{added.toLocaleString("en")}</span>
      )}
      {removed > 0 && (
        <span className="lines-removed">−{removed.toLocaleString("en")}</span>
      )}
    </span>
  );
}

const TICKS = {
  viewed: "Viewed. Click, or press Space, to take that back.",
  changed: "Changed since you viewed it. Click, or press Space, once you have.",
  unknown: "Goober can't say right now whether you have viewed this.",
  none: "Click, or press Space, once you have viewed it.",
};

function Change({
  file,
  mark,
  isCurrent,
  isInFront,
  row,
  choose,
  tick,
}: {
  file: ChangedFile;
  mark: ViewedMark | null | undefined;
  isCurrent: boolean;
  isInFront: boolean;
  row: RowProps;
  choose: (how: "look" | "keep") => void;
  tick: () => void;
}) {
  const { path, old_path, lines, binary } = file;
  const before =
    old_path === null ? undefined : `${RENAMED_FROM} ${marked(old_path)}`;
  const end = path.lastIndexOf("/") + 1;
  const [folder, name] = [path.slice(0, Math.max(0, end - 1)), path.slice(end)];
  const canView = canBeViewed(file);
  const words = wordsFor(file);
  if (mark === "changed") words.push("Changed since you viewed it");
  const said = [
    marked(name),
    folder && `in ${marked(folder)}`,
    ...words,
    before,
    binary && "binary",
    lines && lines.added > 0 && `${lines.added} added`,
    lines && lines.removed > 0 && `${lines.removed} removed`,
    canView && (mark === "viewed" ? "viewed" : "not viewed"),
  ];
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the list has the keys.
    // biome-ignore lint/a11y/useFocusableInteractive: the list has the focus.
    <div
      {...row}
      role="option"
      className="change"
      aria-selected={isCurrent}
      aria-current={isInFront || undefined}
      data-viewed={mark === "viewed" || undefined}
      onClick={() => choose("look")}
      onDoubleClick={() => choose("keep")}
    >
      <InRow said={said}>
        {/* Only for the mouse. Space does the same. */}
        {canView && (
          // biome-ignore lint/a11y/noStaticElementInteractions: see above.
          // biome-ignore lint/a11y/useKeyWithClickEvents: see above.
          <span
            className="change-tick"
            data-ticked={mark === "viewed" || undefined}
            title={TICKS[mark ?? "none"]}
            // It is no click on the file.
            onClick={(event) => {
              event.stopPropagation();
              tick();
            }}
            onDoubleClick={(event) => event.stopPropagation()}
          >
            {mark === "viewed" && <TickIcon />}
          </span>
        )}
        <span className="change-name code">
          <Cut of={name} tail={NAME_TAIL} />
        </span>
        {binary && <span className="soft">binary</span>}
        {lines && <Lines {...lines} />}
        <span className="change-about soft" title={before}>
          {words.map((word) => (
            <span key={word} className="change-word">
              {word}
            </span>
          ))}
          {folder !== "" && <Cut of={folder} />}
        </span>
      </InRow>
    </div>
  );
}

registerDrawerPart({
  id: "changes",
  label: "Changes",
  Icon: ChangesIcon,
  Panel: Changes,
  Mark: ChangesMark,
  followsFolder: true,
});
