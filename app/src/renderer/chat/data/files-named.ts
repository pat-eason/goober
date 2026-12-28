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
const MOST = 6;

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

export function filesFrom({ groups }: SearchResults): FileNamed[] {
  return groups
    .filter(({ kind }) => kind === "file")
    .flatMap(({ hits }) => hits)
    .flatMap(({ id }) => {
      // The id of a file is that of its folder, and then its path.
      const path = id.slice(id.indexOf("/") + 1);
      const at = path.lastIndexOf("/");
      const [name, folder] = [
        path.slice(at + 1),
        path.slice(0, Math.max(0, at)),
      ];
      return isPlain(path) ? { id, name, folder, path } : [];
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

const NONE: readonly FileNamed[] = [];

/** `part` is undefined while nobody writes a name. */
export function useFilesNamed(
  project: Project | undefined,
  part: string | undefined,
): readonly FileNamed[] {
  const id = project?.id;
  const workspace = project?.workspace.id;
  const [found, setFound] = useState(NONE);
  const [latest] = useState(
    () =>
      new Latest(
        ({ text, project }: { text: string; project: string }) =>
          call("search.query", {
            text,
            kinds: ["file"],
            scope: { project },
            limit: MOST,
          }),
        (_, outcome) =>
          setFound("answer" in outcome ? filesFrom(outcome.answer) : NONE),
      ),
  );
  const text = part !== undefined && typedWords(part).length > 0 ? part : "";
  const isAsked = text !== "" && id !== undefined;
  /** How often there can have been more to find than before. */
  const [known, setKnown] = useState(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: there can be more now.
  useEffect(() => {
    if (id !== undefined && text !== "") latest.ask({ text, project: id });
    else {
      latest.forget();
      setFound(NONE);
    }
  }, [latest, id, text, known]);
  // Nobody may have looked at this project at all, and then none is known yet.
  useEffect(() => {
    if (!isAsked || workspace === undefined) return;
    call("search.add_files", { workspace_id: workspace }).then(
      () => setKnown((times) => times + 1),
      () => {},
    );
  }, [isAsked, workspace]);
  return isAsked ? found : NONE;
}
