// The text that goes, on the page on which it is sent. What is in these elements is
// the text to the letter: how it looks is up to the style sheet, and nothing is
// added here, left out or put into words.

import type { ReviewPart } from "@goober/protocol";
import type { Ref } from "react";
import { Button } from "../../settings/parts/parts.tsx";
import { LOOK } from "./words.ts";

/** Each line with the break at its end. Put together they are the text again. */
const linesIn = (text: string): string[] =>
  text.match(/[^\n]*\n|[^\n]+$/g) ?? [];

/** Lines of a file are told apart from the user's own, also where one wraps. */
const Part = ({ from, text }: ReviewPart) =>
  from === "file" ? (
    linesIn(text).map((line, at) => (
      // biome-ignore lint/suspicious/noArrayIndexKey: the text stands still.
      <span key={at} data-from={from}>
        {line}
      </span>
    ))
  ) : (
    <span data-from={from}>{text}</span>
  );

/** Each comment with what is from the file, and a way to leave it out. */
export function CommentsText({
  parts,
  leaveOut,
}: {
  parts: readonly ReviewPart[];
  /** Undefined for the last one that is left. */
  leaveOut: ((comment: string) => void) | undefined;
}) {
  const groups: { comment: string | null; parts: ReviewPart[] }[] = [];
  for (const part of parts) {
    const last = groups.at(-1);
    if (last && last.comment === part.comment_id) last.parts.push(part);
    else groups.push({ comment: part.comment_id, parts: [part] });
  }
  return groups.map(({ comment, parts }, at) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: the text stands still.
    <div key={at} className="send-part">
      <pre>
        {parts.map((part, at) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: the same.
          <Part key={at} {...part} />
        ))}
      </pre>
      {comment !== null && leaveOut && (
        // The first group is what goes before all of them.
        <Button
          weight="quiet"
          aria-label={LOOK.leaveOutOf(at)}
          onClick={() => leaveOut(comment)}
        >
          {LOOK.leaveOut}
        </Button>
      )}
    </div>
  ));
}

/** The user's own text, which they can still change. */
export function NoteText({
  field,
  parts,
  was,
  text,
  write,
}: {
  field: Ref<HTMLTextAreaElement>;
  /** Of what goes. None until the engine has said it. */
  parts: readonly ReviewPart[];
  /** What the user had written when it said that. */
  was: string | undefined;
  text: string;
  /** Undefined once it is on its way. */
  write: ((text: string) => void) | undefined;
}) {
  const goes = parts.filter(({ from }) => from === "user");
  const written = goes.map(({ text }) => text).join("");
  return (
    <>
      {parts.length > 0 && (
        <pre>
          {parts.filter(({ from }) => from !== "user").map(({ text }) => text)}
        </pre>
      )}
      <textarea
        ref={field}
        className="send-note"
        aria-label={LOOK.edit}
        readOnly={write === undefined}
        value={text}
        onChange={({ target }) => write?.(target.value)}
      />
      {goes.length > 0 && written !== was && (
        <>
          <p className="soft">{LOOK.writtenOut}</p>
          <pre>{written}</pre>
        </>
      )}
    </>
  );
}
