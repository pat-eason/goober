// What makes a new workspace of a repository ready: a command, and files that
// git ignores. Both belong to the repository. Nothing here looks for a command
// in the repository, because then its authors would choose what runs.

import { type ReactNode, useEffect, useState } from "react";
import { marked } from "../identifiers/names.tsx";
import { explain, explainCode } from "../nav/data/problems.ts";
import { Field, Problem } from "../settings/parts/parts.tsx";
import { HiddenIn } from "./command.tsx";
import { checkFiles } from "./data.ts";
import { ABOUT_SETUP } from "./words.ts";

/** As it is in the two fields: one file on each line. */
export interface SetupText {
  command: string;
  files: string;
}

export const setupText = (setup: {
  command: string;
  files: readonly string[];
}): SetupText => ({ command: setup.command, files: setup.files.join("\n") });

/** Empty lines say nothing. A name can have spaces in it. */
export const filesIn = (text: string): string[] =>
  text.split("\n").filter((line) => line.trim() !== "");

export const sameSetup = (one: SetupText, other: SetupText): boolean =>
  one.command === other.command &&
  filesIn(one.files).join("\n") === filesIn(other.files).join("\n");

interface Code {
  label: ReactNode;
  value: string;
  onText: (text: string) => void;
  problem?: string | undefined;
  note: ReactNode;
}

/**
 * Text for a program. It grows with what is in it, so nothing is out of sight,
 * and nobody corrects its spelling.
 */
function CodeField({ label, value, onText, problem, note }: Code) {
  return (
    <>
      <Field label={label} note={note} problem={problem}>
        {(wiring) => (
          <textarea
            {...wiring}
            className="input area code-input"
            rows={1}
            dir="ltr"
            spellCheck={false}
            autoCapitalize="off"
            autoComplete="off"
            value={value}
            onChange={({ target }) => onText(target.value)}
          />
        )}
      </Field>
      {/* A problem takes the place of the note, and this one always counts. */}
      {problem !== undefined && <p className="note">{note}</p>}
    </>
  );
}

export function CommandField({
  label = "Run this",
  ...rest
}: Omit<Code, "note" | "label"> & { label?: ReactNode }) {
  return (
    <div className="code-field">
      <CodeField {...rest} label={label} note={ABOUT_SETUP} />
      <HiddenIn command={rest.value} />
    </div>
  );
}

/** Typing is over for a moment, so it is worth asking. */
const PAUSE_MS = 300;

type Checked = { of: string; codes?: (string | null)[]; problem?: string };

/** The files to copy, each with whether it can be. */
export function FilesField({
  repository,
  ...rest
}: Omit<Code, "note" | "label"> & { repository: string }) {
  const files = filesIn(rest.value);
  const asked = JSON.stringify([repository, files]);
  const [checked, setChecked] = useState<Checked>();
  useEffect(() => {
    const [repository, files] = JSON.parse(asked) as [string, string[]];
    if (files.length === 0) return;
    let wanted = true;
    const take = (answer: Omit<Checked, "of">) => {
      if (wanted) setChecked({ of: asked, ...answer });
    };
    const timer = setTimeout(
      () =>
        checkFiles(repository, files).then(
          (codes) => take({ codes }),
          (error) => take({ problem: explain(error) }),
        ),
      PAUSE_MS,
    );
    return () => {
      wanted = false;
      clearTimeout(timer);
    };
  }, [asked]);
  // Never what an earlier text got.
  const now = checked?.of === asked ? checked : undefined;
  return (
    <div className="code-field">
      <CodeField
        {...rest}
        label="Copy these ignored files from your checkout"
        note="One on each line, such as .env. They are copied whether or not the command runs."
      />
      {files.length > 0 && (
        <ul className="checked-files" aria-label="Files to copy">
          {files.map((file, at) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: one can be there twice.
            <li key={at}>
              <bdi className="path">{marked(file)}</bdi>{" "}
              <Verdict
                code={now?.codes?.[at]}
                failed={now?.problem !== undefined}
              />
            </li>
          ))}
        </ul>
      )}
      {files.length > 0 && now?.problem !== undefined && (
        <Problem>{now.problem}</Problem>
      )}
    </div>
  );
}

function Verdict({
  code,
  failed,
}: {
  code: string | null | undefined;
  failed: boolean;
}) {
  if (code === undefined)
    return (
      <span className="note">{failed ? "Could not check" : "Looking"}</span>
    );
  if (code === null) return <span className="note">Can be copied</span>;
  return <span className="bad">{explainCode(code)}</span>;
}
