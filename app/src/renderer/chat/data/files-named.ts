// The files of a project whose names fit what somebody writes after an `@`. What
// was found before stays until there is something newer, so that the list does not
// go blank at each key.

import type { Project, SearchResults } from "@goober/protocol";
import { useEffect, useState } from "react";
import { Latest } from "../../search/data/latest.ts";
import { typedWords } from "../../search/data/words.ts";
import { call } from "../../shell/engine.ts";
import { parts } from "../../shell/hidden.ts";

/** What there is room for beside those who can be asked. */
export const MOST_FILES = 6;

export interface FileNamed {
  id: string;
  name: string;
  /** The folder that it is in, from the top of the project on. */
  folder: string;
  path: string;
}

/** What can stand between backticks, and is what it looks like. */
const isPlain = (path: string): boolean =>
  !/[`\p{Cc}]/u.test(path) &&
  parts(path).every((part) => typeof part === "string");

/** Undefined for one that can't be written into a message. */
export function fileNamed(top: string, path: string): FileNamed | undefined {
  if (!isPlain(path)) return undefined;
  const at = path.lastIndexOf("/");
  return {
    id: `${top}/${path}`,
    name: path.slice(at + 1),
    folder: path.slice(0, Math.max(0, at)),
    path,
  };
}

export function filesFrom({ groups }: SearchResults): FileNamed[] {
  return groups
    .filter(({ kind }) => kind === "file")
    .flatMap(({ hits }) => hits)
    .flatMap(({ id }) => {
      // The id of a file is that of its folder, and then its path.
      const at = id.indexOf("/");
      return fileNamed(id.slice(0, at), id.slice(at + 1)) ?? [];
    });
}

/** The files of this folder whose path is this one, or ends with it. */
export const endsLike = (
  found: SearchResults,
  folder: string,
  end: string,
): string[] =>
  filesFrom(found)
    .filter(({ id, path }) => id === `${folder}/${path}`)
    .map(({ path }) => path)
    .filter((path) => path === end || path.endsWith(`/${end}`));

interface Question {
  text: string;
  project: string;
  /** How often there can have been more to find than before. */
  round: number;
}

const NONE: readonly FileNamed[] = [];
const NOTHING = { files: NONE, text: "", round: 0 };

/**
 * `part` is undefined while nobody writes a name. `isKnown` once all files of the
 * project were looked through for just that.
 */
export function useFilesNamed(
  project: Project | undefined,
  part: string | undefined,
): { files: readonly FileNamed[]; isKnown: boolean } {
  const id = project?.id;
  const workspace = project?.workspace.id;
  const [found, setFound] = useState(NOTHING);
  const [latest] = useState(
    () =>
      new Latest(
        ({ text, project }: Question) =>
          call("search.query", {
            text,
            kinds: ["file"],
            scope: { project },
            limit: MOST_FILES,
          }),
        ({ text, round }, outcome) =>
          setFound(
            "answer" in outcome
              ? { files: filesFrom(outcome.answer), text, round }
              : NOTHING,
          ),
      ),
  );
  const text = part !== undefined && typedWords(part).length > 0 ? part : "";
  const isAsked = text !== "" && id !== undefined;
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (id !== undefined && text !== "")
      latest.ask({ text, project: id, round });
    else {
      latest.forget();
      setFound(NOTHING);
    }
  }, [latest, id, text, round]);
  // Nobody may have looked at this project at all, and then none is known yet.
  useEffect(() => {
    if (!isAsked || workspace === undefined) return;
    call("search.add_files", { workspace_id: workspace }).then(
      () => setRound((rounds) => rounds + 1),
      () => {},
    );
  }, [isAsked, workspace]);
  if (!isAsked) return { files: NONE, isKnown: false };
  const isKnown = found.round > 0 && found.text === text;
  return { files: found.files, isKnown };
}
