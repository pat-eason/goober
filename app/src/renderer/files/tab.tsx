// What is in the tab of a file: all of its text, or what has changed in it. It
// only shows it. It follows the folder for as long as it is on display, as the
// drawer does, and with the same watch.

import type { CompareWith, FileView, LayoutFile } from "@goober/protocol";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { Cut } from "../drawer/cut.tsx";
import { useFolders } from "../drawer/data/folders.ts";
import { Look } from "../drawer/data/look.ts";
import {
  type OpenFolder,
  useLook,
  useOpenFolder,
} from "../drawer/data/open.ts";
import { compareIn } from "../drawer/data/view.ts";
import { goodIn, Nothing, NotWatching, Trouble } from "../drawer/notes.tsx";
import { FolderState } from "../drawer/state.tsx";
import { COMPARED_WITH, RENAMED_FROM } from "../drawer/words.ts";
import { EditorButton } from "../editors/button.tsx";
import { highlightRows, languageOfFile } from "../highlight/highlight.ts";
import { marked } from "../identifiers/names.tsx";
import { hasCode } from "../nav/data/problems.ts";
import { useOne } from "../nav/data/workspace.ts";
import { Button } from "../settings/parts/parts.tsx";
import {
  type Asked,
  agreeTo,
  type Content,
  changed,
  whole,
} from "./data/content.ts";
import { fileBy, pathOf, watchFiles } from "./data/known.ts";
import { sawLine, useWantedLine } from "./data/wanted.ts";
import { Text } from "./text.tsx";
import {
  EMPTY,
  GONE,
  LOOKING,
  NO_FOLDER,
  OTHER_KIND,
  onlyFirst,
  SAYINGS,
  type Saying,
  SHOW_ANYWAY,
  SHOW_SECRETS,
} from "./words.ts";
import "../highlight/highlight.css";
import "./files.css";

/** Enough for the name of the file with the folder that it is in. */
const PATH_TAIL = 32;

const NO_ROWS: Content["rows"] = [];

export const useFile = (ref: string | null): LayoutFile | undefined => {
  const read = () => fileBy(ref);
  return useSyncExternalStore(watchFiles, read, read);
};

interface TabProps {
  file: LayoutFile;
  project: string;
  view: FileView;
  /** What the drawer beside it compares with, as it is stored. */
  compare: CompareWith;
  turned: number;
}

export function FileTab({ file, project: id, view, ...props }: TabProps) {
  const project = useOne("projects", id);
  const folders = useFolders(id);
  const folder = folders?.find(({ id }) => id === file.folder_id);
  const path = pathOf(file);
  if (!project || !folders || path === undefined) return null;
  if (!folder) return <Says {...NO_FOLDER} />;
  if (folder.state !== "ready")
    return <FolderState project={project} folder={folder} />;
  const asked = { ref: file.ref, folder: folder.id, path };
  const compare = compareIn(folder, props);
  const Shown = view === "diff" ? Changed : Whole;
  return (
    <Shown
      // Another one begins anew, with nothing of the one before it.
      key={`${file.ref} ${view} ${compare}`}
      {...{ asked, folder, compare }}
      turned={props.turned}
    />
  );
}

interface ShownProps {
  asked: Asked;
  folder: Parameters<typeof Trouble>[0]["folder"];
  compare: CompareWith;
  turned: number;
}

const Says = ({ title, text, children }: Saying & { children?: ReactNode }) => (
  <Nothing title={title}>
    {text !== undefined && <p>{text}</p>}
    {children}
  </Nothing>
);

/** `ask` stays the same for as long as the question does. */
function useContent(open: OpenFolder, ask: () => Promise<Content>) {
  const look = useMemo(() => new Look(ask), [ask]);
  useEffect(() => open.follow(look), [open, look]);
  return look;
}

function Whole({ asked, ...props }: ShownProps) {
  const { ref, folder, path } = asked;
  const open = useOpenFolder(folder);
  const ask = useMemo(() => whole({ ref, folder, path }), [ref, folder, path]);
  const look = useContent(open, ask);
  return <View {...{ asked, open, look }} {...props} />;
}

/** What it was called in the commit is only in the list of what has changed. */
function Changed(props: ShownProps) {
  const { asked, folder, compare } = props;
  const open = useOpenFolder(asked.folder);
  const changes = open.changes(compare);
  const { answer, problem, isSlow } = useLook(changes);
  if (answer !== undefined) {
    const file = answer.list.files.find(({ path }) => path === asked.path);
    return <Lines {...props} open={open} before={file?.old_path ?? null} />;
  }
  if (problem !== undefined)
    return (
      <Trouble
        folder={folder}
        problem={problem}
        isOld={false}
        again={() => changes.again()}
      />
    );
  return isSlow && <Nothing title={LOOKING} />;
}

function Lines({
  asked,
  open,
  before,
  ...props
}: ShownProps & { open: OpenFolder; before: string | null }) {
  const { ref, folder, path } = asked;
  const { compare } = props;
  const [anyway, setAnyway] = useState(false);
  const old = useRef(before);
  const ask = useMemo(
    () =>
      changed({ ref, folder, path }, compare, {
        before: () => old.current,
        anyway,
      }),
    [ref, folder, path, compare, anyway],
  );
  const look = useContent(open, ask);
  useEffect(() => {
    if (old.current === before) return;
    old.current = before;
    look.refresh();
  }, [before, look]);
  return (
    <View
      {...{ asked, open, look, before }}
      {...props}
      showAnyway={() => setAnyway(true)}
    />
  );
}

function View({
  asked: { ref, folder: id, path },
  folder,
  open,
  look,
  compare,
  turned,
  before = null,
  showAnyway,
}: ShownProps & {
  open: OpenFolder;
  look: Look<Content>;
  /** What it is called in the commit, if that is something else. */
  before?: string | null;
  /** Given for what has changed. */
  showAnyway?: () => void;
}) {
  const seen = useLook(look);
  const { problem, isSlow } = seen;
  const isGone = hasCode(problem, "file_not_found");
  const content = isGone ? undefined : goodIn(seen);
  const isChange = showAnyway !== undefined;
  // What had the keyboard goes away with a click on it.
  const [pressed, setPressed] = useState(0);
  const press = useCallback((then: () => void) => {
    then();
    setPressed((times) => times + 1);
  }, []);
  const wanted = useWantedLine(ref);
  const onSeen = useCallback(() => sawLine(ref), [ref]);
  const name = marked(path.slice(path.lastIndexOf("/") + 1));
  const rows = content?.state === "ok" ? content.rows : NO_ROWS;
  const colors = useMemo(
    () => highlightRows(rows, languageOfFile(path)),
    [rows, path],
  );

  return (
    <div className="view">
      <div className="view-head">
        <p className="view-path code">
          <Cut of={path} tail={PATH_TAIL} spoken />
        </p>
        {content?.lines && isChange && (
          <span className="lines code">
            {content.lines.added > 0 && (
              <span className="lines-added">
                +{content.lines.added.toLocaleString("en")}
              </span>
            )}
            {content.lines.removed > 0 && (
              <span className="lines-removed">
                −{content.lines.removed.toLocaleString("en")}
              </span>
            )}
          </span>
        )}
        {isChange && (
          <span className="soft">Compared with {COMPARED_WITH[compare]}</span>
        )}
        {content && isSlow && <span className="soft">Looking again…</span>}
        {!isGone && <EditorButton folder={id} path={path} />}
        {before !== null && (
          <p className="view-before soft">
            {RENAMED_FROM} <Cut of={before} tail={PATH_TAIL} spoken />
          </p>
        )}
      </div>
      {problem !== undefined && !isGone && (
        <Trouble
          folder={folder}
          problem={problem}
          isOld={content !== undefined}
          again={() => look.again()}
        />
      )}
      <Text
        rows={rows}
        colors={colors}
        width={content?.width ?? 0}
        isChange={isChange}
        label={isChange ? `Changes in ${name}` : `Text of ${name}`}
        place={`${ref} ${isChange ? compare : "whole"}`}
        turned={turned + pressed}
        wanted={isChange ? undefined : wanted}
        onSeen={onSeen}
      >
        {isGone && <Says {...GONE} />}
        {!content && !problem && isSlow && <Nothing title={LOOKING} />}
        {content?.state === "ok" && rows.length === 0 && <Says {...EMPTY} />}
        {content && content.state !== "ok" && (
          <Says {...SAYINGS[content.state]}>
            {content.state === "same" && content.isOtherKind && (
              <p>{OTHER_KIND}</p>
            )}
            {content.state === "asks" && (
              <Button
                onClick={() =>
                  press(() => {
                    agreeTo(ref);
                    look.again();
                  })
                }
              >
                {SHOW_SECRETS}
              </Button>
            )}
            {content.state === "large" && showAnyway && (
              <Button onClick={() => press(showAnyway)}>{SHOW_ANYWAY}</Button>
            )}
          </Says>
        )}
      </Text>
      {content?.of !== undefined && (
        <p className="drawer-foot">{onlyFirst(rows.length, content.of)}</p>
      )}
      <NotWatching folder={open} />
    </div>
  );
}
