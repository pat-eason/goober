// The list that comes with an `@`: who can be asked, and which files can be named.
// The keyboard stays in the field.

import type { Project } from "@goober/protocol";
import {
  type KeyboardEvent,
  type RefObject,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Avatar } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { FileIcon } from "../search/icons.tsx";
import type { Participant } from "./composer.tsx";
import { type FileNamed, useFilesNamed } from "./data/files-named.ts";

/** What is being written right before the caret, if it can be a name. */
function partAt(
  text: string,
  caret: number,
): { from: number; part: string } | undefined {
  const found = /(?:^|[^\p{L}\p{N}_\-.+/\\@])@([\p{L}\p{N}_./-]*)$/u.exec(
    text.slice(Math.max(0, caret - 160), caret),
  );
  const part = found?.[1];
  return part === undefined
    ? undefined
    : { from: caret - part.length - 1, part };
}

type Choice = { who: Participant } | { file: FileNamed };

export function useMentionList(
  field: RefObject<HTMLTextAreaElement | null>,
  text: string,
  {
    participants,
    others,
    lead,
    project,
  }: {
    participants: readonly Participant[];
    others: readonly Participant[];
    lead: Participant | undefined;
    project: Project | undefined;
  },
  write: (text: string) => void,
) {
  const [caret, setCaret] = useState<number>();
  /** Which one the keys led to, among those that fit what was written then. */
  const [picked, setPicked] = useState({ at: 0, part: "" });
  const id = useId();
  /** Where the caret goes once the text is there. */
  const wanted = useRef<number>(undefined);
  useLayoutEffect(() => {
    if (wanted.current === undefined) return;
    field.current?.setSelectionRange(wanted.current, wanted.current);
    setCaret(wanted.current);
    wanted.current = undefined;
  });

  const found = caret === undefined ? undefined : partAt(text, caret);
  const part = found?.part.toLowerCase() ?? "";
  // The dot at the end of a sentence is no part of a handle.
  const bare = part.replace(/[-_./]+$/, "");
  const isHandle = ({ handle }: Participant) => handle.toLowerCase() === bare;
  const isWritten = [...participants, ...others].some(isHandle);
  // Once somebody is written out, Enter sends and does not choose a file.
  const files = useFilesNamed(project, isWritten ? undefined : found?.part);
  const fits = ({ handle, agent }: Participant) =>
    handle !== "" &&
    (handle.toLowerCase().startsWith(part) ||
      written(agent.name).toLowerCase().startsWith(part));
  const asChoice = (who: Participant): Choice => ({ who });
  const groups: { label?: string; all: Choice[] }[] = found
    ? [
        { all: participants.filter(fits).map(asChoice) },
        {
          label: "Not in this session",
          all: others.filter(fits).map(asChoice),
        },
        // They come later than the others, and move none of them.
        { label: "Files", all: files.map((file) => ({ file })) },
      ]
    : [];
  const options = groups.flatMap(({ all }) => all);
  const [only] = options;
  const isDone =
    options.length === 1 &&
    only !== undefined &&
    "who" in only &&
    only.who.handle.toLowerCase() === part;
  const isOpen = options.length > 0 && !isDone;
  const chosen =
    picked.part === part ? Math.min(picked.at, options.length - 1) : 0;
  const pick = (at: number) => setPicked({ at, part });
  const close = () => setCaret(undefined);
  // The keys lead to those that there is no room for.
  useEffect(() => {
    if (isOpen)
      document
        .getElementById(`${id}-${chosen}`)
        ?.scrollIntoView({ block: "nearest" });
  }, [isOpen, chosen, id]);

  const choose = (choice: Choice | undefined) => {
    if (!found || !choice || caret === undefined) return;
    const rest = text.slice(caret);
    // A path is code, for the agent and for whoever reads it later.
    const word =
      "who" in choice ? `@${choice.who.handle}` : `\`${choice.file.path}\``;
    const whole = `${word}${/^\s/.test(rest) ? "" : " "}`;
    wanted.current = found.from + whole.length;
    write(text.slice(0, found.from) + whole + rest);
    // It is written out now, and nothing of it is left to choose.
    pick(0);
    field.current?.focus();
  };
  const follow = () => {
    const { current } = field;
    const isAt = current?.selectionStart === current?.selectionEnd;
    setCaret(isAt ? current?.selectionStart : undefined);
  };

  const option = (choice: Choice) => {
    const index = options.indexOf(choice);
    return (
      // The keyboard is in the field, which names the one that is chosen.
      // biome-ignore lint/a11y/useKeyWithClickEvents: the field has the keys.
      // biome-ignore lint/a11y/useFocusableInteractive: the same.
      <div
        key={"who" in choice ? choice.who.id : choice.file.id}
        id={`${id}-${index}`}
        className="mention-option"
        role="option"
        aria-selected={index === chosen}
        // Or the field would lose the keyboard, and the list would close.
        onPointerDown={(event) => event.preventDefault()}
        onClick={() => choose(choice)}
      >
        {"who" in choice ? (
          <>
            <Avatar
              name={written(choice.who.agent.name)}
              place={choice.who.place}
            />
            <Name of={choice.who.agent.name} />
            <span className="note">@{choice.who.handle}</span>
          </>
        ) : (
          <>
            <span className="mention-file">
              <FileIcon />
            </span>
            <span className="name">{choice.file.name}</span>
            <span className="note mention-folder">{choice.file.folder}</span>
          </>
        )}
      </div>
    );
  };

  const help = [
    lead !== undefined &&
      // With one agent it is all the same, and to a file it doesn't matter.
      participants.length > 1 &&
      options.length > files.length &&
      `Only whoever you mention is asked. Without a mention, ${plainName(lead.agent.name)} answers.`,
    project !== undefined &&
      part === "" &&
      "To name a file, type part of its name.",
  ]
    .filter((each) => each !== false)
    .join(" ");

  return {
    open: () => {
      const { current } = field;
      if (!current) return;
      const { selectionStart: start, selectionEnd: end } = current;
      const before = text.slice(0, start);
      const mark = /(^|\s)$/.test(before) ? "@" : " @";
      wanted.current = start + mark.length;
      write(before + mark + text.slice(end));
      pick(0);
      current.focus();
    },
    /** True when the key was for the list. */
    keyDown: (event: KeyboardEvent): boolean => {
      if (!isOpen) return false;
      const { key, shiftKey, ctrlKey } = event;
      // With Control it leads to the next session.
      const takes = key === "Enter" || (key === "Tab" && !ctrlKey);
      if (key === "ArrowDown") pick((chosen + 1) % options.length);
      else if (key === "ArrowUp")
        pick((chosen + options.length - 1) % options.length);
      else if (takes && !shiftKey) choose(options[chosen]);
      else if (key === "Escape") close();
      else return false;
      event.preventDefault();
      event.stopPropagation();
      return true;
    },
    field: {
      onSelect: follow,
      onBlur: close,
      "aria-autocomplete": "list",
      "aria-controls": isOpen ? id : undefined,
      "aria-activedescendant": isOpen ? `${id}-${chosen}` : undefined,
    } as const,
    list: isOpen && (
      <div className="mentions">
        <div
          role="listbox"
          id={id}
          aria-label={project ? "Agents and files" : "Agents"}
          aria-describedby={help === "" ? undefined : `${id}-help`}
        >
          {groups.map(({ label, all }) =>
            label === undefined ? (
              all.map(option)
            ) : all.length === 0 ? null : (
              // biome-ignore lint/a11y/useSemanticElements: these are no fields.
              <div role="group" key={label} aria-label={label}>
                <p className="note mentions-group" aria-hidden="true">
                  {label}
                </p>
                {all.map(option)}
              </div>
            ),
          )}
        </div>
        {help !== "" && (
          <p className="note mentions-help" id={`${id}-help`}>
            {help}
          </p>
        )}
      </div>
    ),
  };
}
