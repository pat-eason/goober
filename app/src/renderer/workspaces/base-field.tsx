// What a new workspace starts from: a branch, a branch of a remote, a tag, or
// the id of a commit.

import type { RepositoryRefs } from "@goober/protocol";
import { useCallback, useState } from "react";
import { marked } from "../identifiers/names.tsx";
import { useAnswer } from "../nav/data/answer.ts";
import { Field, Problem, TextField } from "../settings/parts/parts.tsx";
import { readRefs } from "./data.ts";
import { shortRef } from "./words.ts";

const KINDS = [
  ["refs/heads/", "Branches"],
  ["refs/remotes/", "Branches of remotes"],
  ["refs/tags/", "Tags"],
] as const;

/** No ref can be called this. */
const OTHER = "?";

/** What can be started from in a repository, asked for when it is another one. */
export function useRefs(repository: string | undefined) {
  const ask = useCallback(
    async (): Promise<RepositoryRefs | undefined> =>
      repository === undefined ? undefined : readRefs(repository),
    [repository],
  );
  return useAnswer(ask);
}

/**
 * Somebody else may have chosen these names, so what they hide is marked. Any
 * name can be typed as well, because the list can be too long to have them all.
 */
export function BaseField({
  label,
  note,
  refs,
  value,
  onChoose,
  none,
  problem,
}: {
  label: string;
  note?: string;
  refs: ReturnType<typeof useRefs>["answer"];
  /** Empty when there is none. */
  value: string;
  onChoose: (value: string) => void;
  /** What the empty one is called, if that can be chosen. */
  none?: string;
  problem?: string | undefined;
}) {
  const [typing, setTyping] = useState(false);
  const names = refs.state === "answered" ? (refs.value?.names ?? []) : [];
  const known = value === "" || names.includes(value);
  return (
    <div className="code-field">
      <Field label={label} note={note} problem={typing ? undefined : problem}>
        {(wiring) => (
          <select
            {...wiring}
            className="input"
            value={typing ? OTHER : value}
            onChange={({ target }) => {
              setTyping(target.value === OTHER);
              onChoose(target.value === OTHER ? "" : target.value);
            }}
          >
            {(none !== undefined || value === "") && (
              <option value="">
                {none ??
                  (refs.state === "asking"
                    ? "Looking at the repository"
                    : "Choose one")}
              </option>
            )}
            {!known && !typing && (
              <option value={value}>{marked(shortRef(value))}</option>
            )}
            {KINDS.map(([prefix, kind]) => {
              const these = names.filter((name) => name.startsWith(prefix));
              return (
                these.length > 0 && (
                  <optgroup key={prefix} label={kind}>
                    {these.map((name) => (
                      <option key={name} value={name} dir="auto">
                        {marked(shortRef(name))}
                      </option>
                    ))}
                  </optgroup>
                )
              );
            })}
            <option value={OTHER}>Another one, or a commit</option>
          </select>
        )}
      </Field>
      {typing && (
        <TextField
          label="Name of the branch or tag, or id of the commit"
          value={value}
          onText={onChoose}
          problem={problem}
        />
      )}
      {refs.state === "failed" && <Problem>{refs.problem}</Problem>}
    </div>
  );
}
