// Before a workspace goes to the Trash: what is in it that exists nowhere else.
//
// What the user agrees to is the report on the screen and no other. Its `seen`
// is taken when they tick the box, so a report that comes after that is another
// question, whatever the box looked like a moment before.

import type { Project, ReportGroup, WorkspaceReport } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { explain, hasCode } from "../nav/data/problems.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button, ButtonLink, Problem } from "../settings/parts/parts.tsx";
import { useTerminals } from "../terminal/data.ts";
import { terminalsAddress } from "../terminal/screen.tsx";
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
  wordsOf,
} from "./report.ts";
import { counted } from "./words.ts";

/** A button that asks, and the dialog it opens. */
export function RemoveButton({ project }: { project: Project }) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Button onClick={() => setAsking(true)}>
        {project.workspace.kind === "worktree"
          ? "Move workspace to the Trash"
          : "Let go of this folder"}
      </Button>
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
          tell(id, {
            did: "trashed",
            place: result.trash_path,
            rescued: result.rescued,
          });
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
              restore it.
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
          {look.state === "failed" && (
            <Stopped project={project} error={look.error} />
          )}
          {look.state === "seen" && (
            <>
              {look.changed && <Changed changes={look.changed} />}
              {worktree && groups.length === 0 && (
                <p role="status">
                  Nothing in this folder exists only there. Goober could look at
                  everything.
                </p>
              )}
              {groups.length > 0 && (
                <div className="report">
                  {groups.map((group) => (
                    <Group key={group.kind} group={group} />
                  ))}
                </div>
              )}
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
                <label className="tick">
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
          {failed && <Stopped project={project} error={failed.error} />}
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

/** Why it can't go. When something runs in it, what that is and where. */
function Stopped({ project, error }: { project: Project; error: unknown }) {
  const inUse = hasCode(error, "workspace_in_use");
  const terminals = [...useTerminals().values()].filter(
    ({ project_id, state }) => project_id === project.id && state === "running",
  );
  if (!inUse) return <Problem>{explain(error)}</Problem>;
  // The engine has seen which of them it is, and only it can.
  const what = error instanceof Error ? error.message : "";
  return (
    <div className="stack">
      <Problem>
        {what === ""
          ? explain(error)
          : `${what.charAt(0).toUpperCase()}${what.slice(1)}.`}
      </Problem>
      {terminals.length > 0 && (
        <div className="buttons">
          <ButtonLink href={terminalsAddress(project.id)}>
            Open {counted(terminals.length, "terminal", "terminals")}
          </ButtonLink>
        </div>
      )}
    </div>
  );
}

function Changed({ changes }: { changes: readonly Change[] }) {
  return (
    <div className="changed-since" role="alert">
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

function Group({ group }: { group: ReportGroup }) {
  const { kind, checked, count, items } = group;
  const { title, note } = wordsOf(kind);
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
      // Nobody else would tell about the first one, and short ones cost nothing.
      open={kind === "ignored" || items.length <= SOME}
    >
      <summary>
        <span className="about-name">{title}</span>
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
