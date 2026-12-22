// The making of a workspace as stops on a track, and what the command prints. A
// step that has nothing to do is no stop.

import type { Project } from "@goober/protocol";
import { marked, written } from "../identifiers/names.tsx";
import { markedCommand } from "./command.tsx";
import { useAttempts } from "./data.ts";
import { useSetup } from "./setup-editor.tsx";
import { LogView, type SetupOutput } from "./setup-log.tsx";
import { progressOf, type Stop } from "./stops.ts";

const SAID: Readonly<Record<Stop, string>> = {
  done: "Done",
  now: "Going on",
  halted: "Stopped here",
  later: "Not yet",
  "left out": "Left out",
};

const list = new Intl.ListFormat("en");

export function SetupProgress({
  project: { id, workspace },
  output,
}: {
  project: Project;
  output: SetupOutput;
}) {
  const setup = useSetup(workspace.repository_id ?? undefined);
  const attempt = useAttempts((all) => all[id]);
  const { command = "", files = [] } = setup ?? {};
  const printed = (output.text ?? "") !== "";
  const runs = command !== "" && attempt !== "skip";
  const at = progressOf(workspace.state, {
    files: files.length > 0,
    runs,
    printed,
    failure: output.failure?.code,
  });
  return (
    <>
      {at && (
        <ol className="stops" aria-label="Progress">
          <One
            stop={at.folder}
            name="Make the branch and its folder"
            note={marked(written(workspace.branch))}
          />
          {files.length > 0 && (
            <One
              stop={at.files}
              name="Copy your ignored files"
              note={list.format(files.map(marked))}
            />
          )}
          {command !== "" && (
            <One
              stop={at.command}
              name="Run the setup command"
              note={runs ? markedCommand(command) : "You left it out this time"}
            />
          )}
        </ol>
      )}
      {workspace.state !== "creating" && (runs || printed) && (
        <LogView
          output={output}
          running={workspace.state === "setup_running"}
        />
      )}
    </>
  );
}

const One = ({
  stop,
  name,
  note,
}: {
  stop: Stop;
  name: string;
  note: string;
}) => (
  <li data-stop={stop} aria-current={stop === "now" ? "step" : undefined}>
    <span className="about">
      <span className="about-name">
        {name}
        <span className="unseen">. {SAID[stop]}.</span>
      </span>
      <span className="note code-note">{note}</span>
    </span>
  </li>
);
