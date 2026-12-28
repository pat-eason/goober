// The branch of a new project: one that Goober makes, or one that is there. What
// git would say to a name stands at the field while it is typed.

import type { Project, RepositoryRefs } from "@goober/protocol";
import { useId } from "react";
import { marked, plainName, written } from "../identifiers/names.tsx";
import type { Answer } from "../nav/data/answer.ts";
import { useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { TextField } from "../settings/parts/parts.tsx";
import { BaseField } from "./base-field.tsx";
import {
  branchMeant,
  inTheWay,
  isUnfinished,
  LOCAL,
  localName,
  openable,
  whyNotBranch,
} from "./branch.ts";
import { FetchLine } from "./fetch-line.tsx";
import { shortRef } from "./words.ts";

export type Refs = Answer<RepositoryRefs | undefined>;

/** A new branch, or one that is there. */
export type Way = "new" | "existing";

const NOTHING: readonly string[] = [];

/** What is wrong with the name of a new one, and what can be done about it. */
export function newBranchProblem(
  name: string,
  refs: Refs,
): { says: string; exists: boolean } | undefined {
  const says = whyNotBranch(name);
  if (says !== undefined) return { says, exists: false };
  const names = refs.state === "answered" ? refs.value?.names : undefined;
  return inTheWay(name, names ?? NOTHING);
}

/** The branch that was typed or picked, and what is known about it. */
export interface Existing {
  /** Its full name. Undefined when there is none like that. */
  ref: string | undefined;
  /** What it is called in this repository. */
  name: string;
  /** The folder that has it, and the project if it is one of Goober's. */
  folder: string | undefined;
  project: Project | undefined;
}

export function useExisting(
  typed: string,
  repository: string,
  refs: Refs,
): Existing {
  const projects = useAll("projects");
  const known = refs.state === "answered" ? refs.value : undefined;
  const remotes = known?.remotes ?? NOTHING;
  const ref = branchMeant(typed, known?.names ?? NOTHING, remotes);
  const name = ref === undefined ? typed.trim() : localName(ref, remotes);
  const folder =
    ref === LOCAL + name
      ? known?.checked_out.find((each) => each.name === ref)?.path
      : undefined;
  const project =
    folder === undefined
      ? undefined
      : [...projects.values()].find(
          ({ workspace }) =>
            workspace.repository_id === repository &&
            written(workspace.path) === folder,
        );
  return { ref, name, folder, project };
}

/** Why this one can't be opened. Undefined when it can. */
export function existingProblem(
  typed: string,
  { ref, name, folder, project }: Existing,
  refs: Refs,
): string | undefined {
  if (typed.trim() === "") return "Choose the branch to open.";
  if (refs.state !== "answered") return undefined;
  if (ref === undefined)
    // With a list that is cut off, the engine is the one that knows.
    return refs.value?.truncated
      ? undefined
      : `There is no branch ${marked(typed.trim())} here.${
          refs.value?.remotes.length
            ? " If somebody pushed it, fetch first."
            : ""
        }`;
  if (project !== undefined)
    return `The project ${plainName(project.name)} has ${marked(name)} already.`;
  if (folder !== undefined)
    return `${marked(name)} is checked out in ${marked(folder)}. Switch to another branch there first.`;
  return undefined;
}

/** For somebody who meant to begin what they have begun already. */
export const GoToProject = ({
  project: { id, name },
}: {
  project: Project;
}) => (
  <a className="button button-quiet" href={placeOf.project(id)}>
    Go to {plainName(name)}
  </a>
);

export function BranchPart({
  id: repositoryId,
  isQuiet,
  repository,
  way,
  setWay,
  refs,
  again,
  branch,
  setBranch,
  base,
  setBase,
  typed,
  setTyped,
  existing,
  problems,
}: {
  /** The repository. */
  id: string;
  /** What is wrong with the branch is said somewhere else already. */
  isQuiet: boolean;
  /** What it is called, for a sentence. */
  repository: string;
  way: Way;
  setWay: (way: Way) => void;
  refs: Refs;
  /** Ask for them again. */
  again: () => void;
  /** Of a new one. */
  branch: string;
  setBranch: (name: string) => void;
  base: string;
  setBase: (base: string) => void;
  /** Of one that is there. */
  typed: string;
  setTyped: (name: string) => void;
  existing: Existing;
  /** What came of the last try. */
  problems: Readonly<
    Record<"branch" | "base" | "existing", string | undefined>
  >;
}) {
  const id = useId();
  const known = refs.state === "answered" ? refs.value : undefined;
  const wrong = isQuiet ? undefined : newBranchProblem(branch, refs);
  const { project: owner } = useExisting(branch, repositoryId, refs);
  const isWaiting = isUnfinished(branch);
  return (
    <fieldset className="plain branch-part">
      <legend className="unseen">Branch</legend>
      <div className="run-choice">
        {(
          [
            ["new", "New branch"],
            ["existing", "Existing branch"],
          ] as const
        ).map(([each, label]) => (
          <label key={each}>
            <input
              type="radio"
              name={id}
              checked={way === each}
              onChange={() => setWay(each)}
            />
            {label}
          </label>
        ))}
      </div>
      {way === "new" ? (
        <div className="two">
          <div className="code-field">
            <TextField
              label="Branch"
              value={branch}
              onText={setBranch}
              problem={problems.branch ?? (isWaiting ? undefined : wrong?.says)}
            />
            {wrong?.exists === true &&
              (owner ? (
                <GoToProject project={owner} />
              ) : (
                <button
                  type="button"
                  className="button button-quiet"
                  onClick={() => {
                    setTyped(branch);
                    setWay("existing");
                  }}
                >
                  Open that one
                </button>
              ))}
          </div>
          <BaseField
            label="Start from"
            refs={refs}
            value={base}
            onChoose={setBase}
            problem={problems.base}
          />
        </div>
      ) : (
        <div className="code-field">
          <TextField
            label="Branch"
            value={typed}
            onText={setTyped}
            list={`${id}branches`}
            placeholder="Type or paste its name"
            note={
              existing.ref === undefined || existing.ref.startsWith(LOCAL)
                ? `Any branch of ${repository}, also one that was only fetched.`
                : `Makes ${marked(existing.name)} here, and it follows ${marked(shortRef(existing.ref))}.`
            }
            problem={
              problems.existing ??
              (existing.folder === undefined
                ? undefined
                : existingProblem(typed, existing, refs))
            }
          />
          <datalist id={`${id}branches`}>
            {openable(known?.names ?? NOTHING, known?.remotes ?? NOTHING).map(
              (name) => (
                <option key={name} value={shortRef(name)} />
              ),
            )}
          </datalist>
          {existing.project && <GoToProject project={existing.project} />}
        </div>
      )}
      <FetchLine
        key={repositoryId}
        repository={repositoryId}
        remotes={known?.remotes ?? NOTHING}
        at={known?.fetched_at ?? null}
        again={again}
      />
    </fieldset>
  );
}
