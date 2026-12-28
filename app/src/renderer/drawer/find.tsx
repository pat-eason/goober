// Finding a text in all files of the folder: a field above the tree, and what was
// found in place of the tree while there is something in the field.

import type { FoundLines } from "@goober/protocol";
import {
  type KeyboardEvent,
  type RefObject,
  useEffect,
  useMemo,
  useRef,
} from "react";
import { marked } from "../identifiers/names.tsx";
import { explain, hasCode } from "../nav/data/problems.ts";
import { SearchIcon } from "../search/icons.tsx";
import { Marked } from "../search/text.tsx";
import { Button } from "../settings/parts/parts.tsx";
import { DownIcon, Icon } from "../shell/icons.tsx";
import { shortcutOf, signsOf } from "../workarea/keys.ts";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { Cut } from "./cut.tsx";
import {
  type Finder,
  type FoundRow,
  isLine,
  keyOfFile,
  onFind,
  rowsOf,
  takeFind,
  useFinding,
} from "./data/find.ts";
import type { OpenFolder } from "./data/open.ts";
import { Nothing, Trouble } from "./notes.tsx";
import { openingIn } from "./opening.ts";
import type { PartProps } from "./parts.ts";
import { InRow, type RowProps, Rows } from "./rows.tsx";
import { FIND, foundIn, notSearched } from "./words.ts";

const keyOf = ({ key }: FoundRow): string => key;

const ClearIcon = () => (
  <Icon>
    <path d="M4.500 4.500l7 7M11.500 4.500l-7 7" />
  </Icon>
);

export function FindField({
  finder,
  folder,
  below,
}: {
  finder: Finder;
  folder: string;
  /** What has the list. */
  below: RefObject<HTMLElement | null>;
}) {
  const { text } = useFinding(finder);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const come = () => {
      if (!takeFind(folder)) return;
      field.current?.focus();
      field.current?.select();
    };
    come();
    return onFind(come);
  }, [folder]);
  const onKeyDown = (event: KeyboardEvent) => {
    const { key, nativeEvent } = event;
    // The key belongs to whoever is still putting a character together.
    if (nativeEvent.isComposing) return;
    if (key === "Escape" && text !== "") finder.type("");
    else if (key === "ArrowDown" || key === "Enter") {
      const list = below.current?.querySelector<HTMLElement>(".rows-list");
      if (!list) return;
      list.focus();
    } else return;
    event.preventDefault();
  };
  return (
    <div className="find-field">
      <span className="find-sign">
        <SearchIcon />
      </span>
      <input
        ref={field}
        type="text"
        value={text}
        maxLength={200}
        placeholder={FIND.name}
        aria-label={FIND.name}
        aria-keyshortcuts={shortcutOf("find_in_files")}
        title={`${FIND.name} ${signsOf("find_in_files")}`}
        spellCheck={false}
        autoComplete="off"
        onChange={({ target }) => finder.type(target.value)}
        onKeyDown={onKeyDown}
      />
      {text !== "" && (
        <button
          type="button"
          className="find-clear"
          aria-label={FIND.clear}
          title={FIND.clear}
          onClick={() => {
            finder.type("");
            field.current?.focus();
          }}
        >
          <ClearIcon />
        </button>
      )}
    </div>
  );
}

export function Found({
  finder,
  files,
  ...props
}: PartProps & { finder: Finder; files: OpenFolder }) {
  const { answer, problem, isSlow, isOld, closed, current } =
    useFinding(finder);
  useEffect(() => {
    // What changed while nobody looked is told to nobody.
    finder.again();
    return files.follow(finder);
  }, [finder, files]);
  const rows = useMemo(
    () => (answer ? rowsOf(answer, closed) : []),
    [answer, closed],
  );
  const looked = useRef<string>(undefined);

  if (problem !== undefined)
    return hasCode(problem, "search_for_key") ? (
      <Nothing title={explain(problem)} />
    ) : (
      <Trouble
        folder={props.folder}
        problem={problem}
        isOld={false}
        again={() => finder.again()}
      />
    );
  if (answer === undefined) return isSlow && <Nothing title={FIND.looking} />;
  const { found, text } = answer;

  const file = openingIn(props, "whole");
  const open = (row: FoundRow, how: keyof typeof file) => {
    finder.go(row.key);
    if (!isLine(row)) {
      if (how !== "keep") finder.close(row.path, row.isOpen);
      return;
    }
    // The second time in a row it is meant to stay.
    const again = how === "enter" && looked.current === row.key;
    looked.current = row.key;
    if (again) file.enter(row.path, row.line);
    else file[how === "keep" ? "keep" : "look"](row.path, row.line);
  };
  const onKey = (row: FoundRow, { key }: KeyboardEvent) => {
    if (key === "Enter" || key === " ") {
      open(row, key === "Enter" ? "enter" : "look");
      return true;
    }
    if (key === "ArrowRight" || key === "ArrowLeft") {
      if (isLine(row)) return key === "ArrowLeft" ? keyOfFile(row.path) : true;
      finder.close(row.path, key === "ArrowLeft");
      return true;
    }
    return false;
  };

  return (
    <>
      <div className="found-top" role="status">
        <p>{isSlow ? FIND.looking : foundIn(found)}</p>
        {isOld && !isSlow && (
          <p className="found-old">
            {FIND.old}{" "}
            <Button weight="quiet" onClick={() => finder.again()}>
              {FIND.again}
            </Button>
          </p>
        )}
      </div>
      {rows.length === 0 ? (
        <Nothing title={FIND.nothing(marked(text))}>
          <p>{FIND.why}</p>
        </Nothing>
      ) : (
        <Rows
          // Another answer begins at its top.
          key={text}
          items={rows}
          keyOf={keyOf}
          // The first name of a file says nothing that the lines don't.
          current={current ?? rows.find(isLine)?.key}
          setCurrent={(key) => finder.go(key)}
          onKey={onKey}
          role="tree"
          label={FIND.list}
          draw={(row, isCurrent, rowProps) => (
            <Row
              {...{ row, isCurrent }}
              props={rowProps}
              choose={() => open(row, "look")}
              keep={() => open(row, "keep")}
            />
          )}
        />
      )}
      <LeftOut found={found} />
    </>
  );
}

function LeftOut({ found }: { found: FoundLines }) {
  const note = notSearched(found.left_out);
  return note !== undefined && <p className="drawer-foot">{note}</p>;
}

function Row({
  row,
  isCurrent,
  props: { id },
  choose,
  keep,
}: {
  row: FoundRow;
  isCurrent: boolean;
  props: RowProps;
  choose: () => void;
  keep: () => void;
}) {
  const slash = row.path.lastIndexOf("/");
  const [folder, name] = [
    row.path.slice(0, Math.max(0, slash)),
    row.path.slice(slash + 1),
  ];
  const isOpen = isLine(row) ? undefined : row.isOpen;
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the tree has the keys.
    // biome-ignore lint/a11y/useFocusableInteractive: the tree has the focus.
    <div
      id={id}
      role="treeitem"
      className={isLine(row) ? "file found-line" : "file found-file"}
      aria-level={isLine(row) ? 2 : 1}
      aria-expanded={isOpen}
      aria-selected={isCurrent}
      onClick={choose}
      onDoubleClick={keep}
      title={isLine(row) ? undefined : marked(row.path)}
    >
      {isLine(row) ? (
        <InRow said={[marked(row.text.text), FIND.line(row.line)]}>
          <span className="found-number code">{row.line}</span>
          <span className="found-text code">
            <Marked of={row.text} />
          </span>
        </InRow>
      ) : (
        <InRow said={[marked(name), marked(folder), FIND.lines(row.count)]}>
          <span className="file-open">
            <DownIcon />
          </span>
          <KindIcon kind="file" />
          <span className="file-name code">
            <Cut of={name} />
          </span>
          <span className="found-folder code">
            <Cut of={folder} />
          </span>
          <span className="drawer-count">{row.count}</span>
        </InRow>
      )}
    </div>
  );
}
