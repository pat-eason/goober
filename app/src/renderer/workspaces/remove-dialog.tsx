// Before a workspace goes to the Trash: what is in it that exists nowhere else.
//
// What the user agrees to is the report on the screen and no other. Its `seen`
// is taken when they tick the box, so a report that comes after that is another
// question, whatever the box looked like a moment before.

import type { Project, ReportGroup, WorkspaceReport } from "@goober/protocol";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { explain, hasCode } from "../nav/data/problems.ts";
import { goTo } from "../nav/places.ts";
import { addressOfProgram } from "../session/address.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { useTerminals } from "../terminal/data.ts";
import { readReport, removeWorkspace } from "./data.ts";
import { Dialog } from "./dialog.tsx";
import { tell } from "./outcomes.tsx";
import {
  amount,
  type Change,
  changes,
  ignoredLines,
  inOrder,
  type Line,
  listsFiltered,
  wordsOf,
} from "./report.ts";
import { counted, NOT_STAGED } from "./words.ts";

/**
 * Under every report. Git goes by its own record of the files, and what a
 * program has done to that nobody can see.
 */
const ABOUT_GIT =
  "A program that ran in this folder could have made git miss some changes. Those would go to the Trash with the folder.";

/** With the changed files, where somebody wonders about them. */
const ABOUT_FILTERS =
  "Files that a filter manages, such as Git LFS, can be listed without having changed.";

/** In these the folder is there, and nothing is being done with it. */
export const canGo = ({ workspace: { path, state } }: Project): boolean =>
  path !== "purged" && (state === "ready" || state === "setup_failed");

/** What is on every button that opens the dialog. */
export const goWords = ({ workspace: { kind } }: Project): string =>
  kind === "worktree" ? "Move workspace to the Trash" : "Let go of this folder";

/**
 * A button that asks, and the dialog it opens. Nothing when the folder can't go.
 * The engine says that it is going while it looks at it for the last time, and
 * the dialog has to be there when it finds something new.
 */
export function RemoveButton({
  project,
  around,
}: {
  project: Project;
  around: (button: ReactNode) => ReactNode;
}) {
  const [asking, setAsking] = useState(false);
  if (!asking && !canGo(project)) return null;
  return (
    <>
      {around(
        <Button onClick={() => setAsking(true)}>{goWords(project)}</Button>,
      )}
      {asking && (
        <RemoveDialog project={project} closed={() => setAsking(false)} />
      )}
    </>
  );
}

type Look =
  | { state: "looking" }
  | { state: "failed"; error: unknown }
  | {
      state: "seen";
      report: WorkspaceReport;
      /** Since the report that was here before, if there was one. */
      changed: Change[] | undefined;
    };

export function RemoveDialog({
  project,
  closed,
}: {
  project: Project;
  closed: () => void;
}) {
  const { id, name, workspace } = project;
  const worktree = workspace.kind === "worktree";
  const [look, setLook] = useState<Look>({ state: "looking" });
  const [round, setRound] = useState(0);
  /** The `seen` of the report that the user has ticked off. */
  const [agreed, setAgreed] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<{ error: unknown }>();
  const there = useRef(false);

  // biome-ignore lint/correctness/useExhaustiveDependencies: another round asks again.
  useEffect(() => {
    let wanted = true;
    there.current = true;
    setLook({ state: "looking" });
    readReport(workspace.id).then(
      (report) => {
        if (wanted) setLook({ state: "seen", report, changed: undefined });
      },
      (error) => {
        if (wanted) setLook({ state: "failed", error });
      },
    );
    return () => {
      wanted = false;
      there.current = false;
    };
  }, [workspace.id, round]);

  const report = look.state === "seen" ? look.report : undefined;
  const groups = report ? inOrder(report.groups) : [];
  const ticked = report !== undefined && agreed === report.seen;
  const stuck = groups.some(({ kind }) => kind === "nested_worktree");
  const free = report !== undefined && (groups.length === 0 || ticked);

  const remove = async (report: WorkspaceReport, close: () => void) => {
    if (busy || !free) return;
    setBusy(true);
    setFailed(undefined);
    try {
      const result = await removeWorkspace(workspace.id, report.seen);
      switch (result.outcome) {
        case "trashed":
          // The page of the project says where it is. This is for what it
          // doesn't know, and takes away what was said about the folder before.
          tell(
            id,
            result.trash_path === null || result.rescued !== null
              ? {
                  did: "trashed",
                  place: result.trash_path,
                  rescued: result.rescued,
                }
              : undefined,
          );
          close();
          break;
        case "unlinked":
          toast({
            text: `${plainName(name)} let go of its folder. Nothing in the folder changed.`,
          });
          close();
          break;
        default:
          setAgreed(undefined);
          setLook({
            state: "seen",
            report: result.report,
            changed: changes(report, result.report),
          });
          announce("Nothing was moved. The folder has changed. Look again.");
          if (!there.current)
            toast({
              text: `${plainName(name)} was not moved to the Trash, because its folder had changed since you looked.`,
            });
      }
    } catch (error) {
      if (there.current) setFailed({ error });
      else toast({ text: explain(error) });
    }
    setBusy(false);
  };

  return (
    <Dialog
      title={
        worktree
          ? `Move ${plainName(name)} to the Trash?`
          : `Let ${plainName(name)} go of its folder?`
      }
      closed={closed}
    >
      {(close) => (
        <>
          {worktree ? (
            <p>
              Moves the folder to the Trash. Nothing is deleted. Put it back to
              restore it. <span className="note">{NOT_STAGED}</span>
            </p>
          ) : (
            <p>
              Every file stays where it is, as it is. Only Goober's link to the
              folder goes, and the project closes. There is no way to link it
              again, except a new project.
            </p>
          )}
          {look.state === "looking" && (
            <p className="note" role="status">
              Looking at what is in the folder.
            </p>
          )}
          {worktree && <Running project={project} />}
          {look.state === "failed" && <Stopped error={look.error} />}
          {look.state === "seen" && (
            <>
              {look.changed && <Changed changes={look.changed} />}
              {worktree && groups.length === 0 && (
                <p role="status">Nothing in this folder exists only there.</p>
              )}
              {groups.length > 0 && (
                <div className="report">
                  {groups.map((group) => (
                    <Group
                      key={group.kind}
                      group={group}
                      filtered={
                        group.kind === "changed" && listsFiltered(look.report)
                      }
                    />
                  ))}
                </div>
              )}
              {worktree && <p className="note">{ABOUT_GIT}</p>}
              {worktree && (
                <p className="soft">
                  Staying put: the branch{" "}
                  <bdi className="path">
                    {marked(written(workspace.branch))}
                  </bdi>{" "}
                  with its commits, your own checkout, and every session in this
                  project.
                </p>
              )}
              {groups.length > 0 && !stuck && (
                <label className="looked">
                  <input
                    type="checkbox"
                    checked={ticked}
                    onChange={({ target }) =>
                      setAgreed(target.checked ? look.report.seen : undefined)
                    }
                  />
                  I've looked at what's in this folder
                </label>
              )}
            </>
          )}
          {failed && <Stopped error={failed.error} />}
          {busy && (
            <p className="note" role="status">
              Goober looks at every file once more, and then moves the folder.
            </p>
          )}
          <div className="buttons">
            {report !== undefined && !stuck && (
              <Button
                weight="main"
                busy={busy}
                disabled={!free}
                onClick={() => void remove(report, close)}
              >
                {worktree ? "Move to the Trash" : "Let go"}
              </Button>
            )}
            {look.state === "failed" && (
              <Button onClick={() => setRound((round) => round + 1)}>
                Look again
              </Button>
            )}
            <Button weight="quiet" onClick={close}>
              {busy ? "Close" : "Keep it"}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}

/** Why it can't go. When something works in it, the engine says what. */
function Stopped({ error }: { error: unknown }) {
  const said = error instanceof Error ? error.message : "";
  return (
    <Problem>
      {hasCode(error, "workspace_in_use") && said !== ""
        ? `${said.charAt(0).toUpperCase()}${said.slice(1)}.`
        : explain(error)}
    </Problem>
  );
}

/** Said before the user looks at everything, because it would be for nothing. */
function Running({ project }: { project: Project }) {
  const running = [...useTerminals().values()].filter(
    ({ project_id, state }) => project_id === project.id && state === "running",
  );
  const { busy, problem, run } = useAction();
  const [first] = running;
  if (first === undefined) return null;
  const { length: open } = running;
  return (
    <div className="workspace-warning" role="status">
      <p>
        {counted(open, "terminal is", "terminals are")} open in this project. As
        long as one works in this folder, it can't be moved.
      </p>
      <Button
        busy={busy}
        onClick={() =>
          void run(async () =>
            goTo(await addressOfProgram("terminal", first.id, project.id)),
          )
        }
      >
        {open === 1 ? "Open the terminal" : "Open one of the terminals"}
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

function Changed({ changes }: { changes: readonly Change[] }) {
  return (
    <div className="workspace-warning" role="alert">
      <p className="about-name">
        The folder has changed since you looked, so nothing was moved.
      </p>
      {changes.length === 0 ? (
        <p>
          The lists are the same, but something in one of these files is not.
        </p>
      ) : (
        <ul>
          {changes.map(({ kind, added, gone, was, now }) => (
            <li key={kind}>
              {wordsOf(kind).title}:{" "}
              {was === now ? now : `${was} then, ${now} now`}.
              {added.length > 0 && <Some label="New" texts={added} />}
              {gone.length > 0 && (
                <Some label="Not there any more" texts={gone} />
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** All of them are in the report below. */
const SOME = 5;

const Some = ({
  label,
  texts,
}: {
  label: string;
  texts: readonly string[];
}) => (
  <>
    {" "}
    {label}:{" "}
    {texts.slice(0, SOME).map((text, at) => (
      <span key={text}>
        {at > 0 && ", "}
        <bdi className="path">{marked(text)}</bdi>
      </span>
    ))}
    {texts.length > SOME &&
      `, and ${(texts.length - SOME).toLocaleString("en")} more`}
    .
  </>
);

/** The full id of a commit before its subject. The start of it is enough. */
const COMMIT = /^([0-9a-f]{9})[0-9a-f]{31,}(?= )/;

function Group({
  group,
  filtered,
}: {
  group: ReportGroup;
  /** Some of them can be here only because no filter ran. */
  filtered: boolean;
}) {
  const { kind, checked, count, items } = group;
  const words = wordsOf(kind);
  const note = filtered ? ABOUT_FILTERS : words.note;
  const lines: Line[] =
    kind === "ignored"
      ? ignoredLines(items)
      : // Their ids say nothing to anybody.
        kind === "parked_run"
        ? []
        : items.map(({ text, copied }) => ({
            items: [{ text: text.replace(COMMIT, "$1"), copied }],
          }));
  const more = count - items.length;
  return (
    <details
      className="report-group"
      data-group={kind}
      data-checked={checked}
      // Nobody else would tell about the first one, a large number of the second
      // needs its reason, and short ones cost nothing.
      open={kind === "ignored" || filtered || items.length <= SOME}
    >
      <summary>
        <span className="about-name">{words.title}</span>
        <span className="report-amount">{amount(group)}</span>
      </summary>
      {!checked && (
        <p className="bad">
          Goober couldn't look at all of this, so there may be more here than it
          says.
        </p>
      )}
      {note !== undefined && <p className="note">{note}</p>}
      {lines.length > 0 && (
        <ul>
          {lines.map((line) => (
            <Entry key={line.folder ?? line.items[0]?.text} line={line} />
          ))}
        </ul>
      )}
      {more > 0 && (
        <p className="note">
          And {more.toLocaleString("en")} more that aren't listed here.
        </p>
      )}
    </details>
  );
}

function Entry({ line: { folder, items } }: { line: Line }) {
  return (
    <li>
      {folder !== undefined && (
        <>
          <bdi className="path">{marked(folder)}</bdi>{" "}
          <span className="note">{items.length} in it: </span>
        </>
      )}
      {items.map(({ text, copied }, at) => (
        <span key={text}>
          {at > 0 && ", "}
          <bdi className="path">{marked(text)}</bdi>
          {copied && (
            <span className="note">
              {" "}
              copied by Goober, and your checkout has the same
            </span>
          )}
        </span>
      ))}
    </li>
  );
}
