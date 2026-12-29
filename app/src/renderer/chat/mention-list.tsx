// What comes with an `@`: who can be asked, and which files can be named.

import type { Place, Project } from "@goober/protocol";
import { Avatar } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { FileIcon } from "../search/icons.tsx";
import { filesMissing } from "../workspaces/folder-line.tsx";
import type { Participant } from "./composer.tsx";
import { type FileNamed, useFilesNamed } from "./data/files-named.ts";
import { useFilesNear } from "./data/files-near.ts";
import type { Offer, Option } from "./options.tsx";

/**
 * What is being written right before the caret, if it can be a name. Some characters
 * are only in names of files, such as in `src/[id]/+page.ts`.
 */
export function partAt(
  text: string,
  caret: number,
): { from: number; part: string } | undefined {
  const found = /(?:^|[^\p{L}\p{N}_\-.+/\\@])@([\p{L}\p{N}_.\-/[\]+$]*)$/u.exec(
    text.slice(Math.max(0, caret - 160), caret),
  );
  const part = found?.[1];
  return part === undefined
    ? undefined
    : { from: caret - part.length - 1, part };
}

/** With a folder or an ending. A name alone can be that of anybody. */
const isLikeFile = (part: string): boolean => /[./][\p{L}\p{N}_[]/u.test(part);

const FILES = {
  first: "To name a file, type part of its name.",
  more: "Type part of a name to find another file.",
  none: "There is no such file here. Goober leaves out what git ignores, and you can still write the path yourself.",
  noProject: "Choose a project to name its files as well.",
} as const;

export interface Who {
  participants: readonly Participant[];
  others: readonly Participant[];
  lead: Participant | undefined;
  project: Project | undefined;
  /** Where files are open in tabs, if there are tabs here. */
  place: Place | undefined;
}

/** `put` writes a word in place of what is there from one place to another. */
export function useMentions(
  text: string,
  caret: number | undefined,
  { participants, others, lead, project, place }: Who,
  put: (from: number, to: number, word: string) => void,
): Offer | undefined {
  const found = caret === undefined ? undefined : partAt(text, caret);
  const part = found?.part.toLowerCase() ?? "";
  // The dot at the end of a sentence is no part of a handle.
  const bare = part.replace(/[-_./]+$/, "");
  const isHandle = ({ handle }: Participant) => handle.toLowerCase() === bare;
  const isWritten = [...participants, ...others].some(isHandle);
  const isBare = found !== undefined && part === "";
  // Once somebody is written out, Enter sends and does not choose a file.
  const named = useFilesNamed(project, isWritten ? undefined : found?.part);
  const near = useFilesNear(project, place, isBare);
  if (caret === undefined || found === undefined) return undefined;

  const files = isBare ? near : named.files;
  const fits = ({ handle, agent }: Participant) =>
    handle !== "" &&
    (handle.toLowerCase().startsWith(part) ||
      written(agent.name).toLowerCase().startsWith(part));
  const write = (word: string) => () => put(found.from, caret, word);
  const person = (who: Participant): Option => ({
    id: who.id,
    shown: <Person who={who} />,
    choose: write(`@${who.handle}`),
  });
  const own = participants.filter(fits);
  const rest = others.filter(fits);
  const people = [...own, ...rest];
  const [only] = people;
  const isAlone = people.length === 1 && files.length === 0;
  // It is written out, and there is nothing left to choose.
  if (isAlone && only?.handle.toLowerCase() === part) return undefined;

  const isNothing = people.length + files.length === 0;
  const missing = project && filesMissing(project.workspace.state);
  const help = [
    lead !== undefined &&
      // With one agent it is all the same, and to a file it doesn't matter.
      participants.length > 1 &&
      people.length > 0 &&
      `Only whoever you mention is asked. Without a mention, ${plainName(lead.agent.name)} answers.`,
    project === undefined
      ? isBare && FILES.noProject
      : missing !== undefined
        ? (isBare || isNothing) && missing
        : isBare
          ? files.length > 0
            ? FILES.more
            : FILES.first
          : isNothing && named.isKnown && isLikeFile(part) && FILES.none,
  ].filter((each) => typeof each === "string");
  return {
    written: `@${part}`,
    label: project ? "Agents and files" : "Agents",
    groups: [
      { all: own.map(person) },
      { label: "Not in this session", all: rest.map(person) },
      // They come later than the others, and move none of them.
      {
        label: "Files",
        all: files.map((file) => ({
          id: file.id,
          shown: <NamedFile file={file} />,
          // A path is code, for the agent and for whoever reads it later.
          choose: write(`\`${file.path}\``),
        })),
      },
    ],
    help: help.length === 0 ? undefined : help.join(" "),
  };
}

const Person = ({ who }: { who: Participant }) => (
  <>
    <Avatar name={written(who.agent.name)} place={who.place} />
    <Name of={who.agent.name} />
    <span className="note">@{who.handle}</span>
  </>
);

const NamedFile = ({ file: { name, folder } }: { file: FileNamed }) => (
  <>
    <span className="mention-file">
      <FileIcon />
    </span>
    <span className="name">{name}</span>
    <span className="note mention-folder" title={folder}>
      {folder}
    </span>
  </>
);
