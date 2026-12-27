// What the coding tool gets, to the letter: the text of the preview as plain
// text, with what somebody wrote darker than the lines that Goober puts around it.
// Nothing here is a link, and nothing is folded away.

import { useEffect, useRef } from "react";
import type { Piece } from "./data/pieces.ts";
import { whenSeen } from "./seen.ts";
import { TEXT } from "./words.ts";

/**
 * As long as the lines above what the user wrote, for when the engine has not
 * answered yet. It is not seen and not read out. It keeps the place, so that what
 * somebody reads already stays where it is.
 */
const PLACE = `The user sent the text below from Goober.

This is what the user wants done. The user has read it and started you with it.
\`\`\`
`;

export function WholeText({
  pieces,
  read,
  noteRead,
  label,
}: {
  pieces: readonly Piece[];
  read: ReadonlySet<string>;
  /** These parts were on the screen, each to its end. */
  noteRead: (parts: readonly string[]) => void;
  label: string;
}) {
  const box = useRef<HTMLPreElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `noteRead` is new each time, and the ends are those of `pieces`.
  useEffect(() => {
    const ends = [
      ...(box.current?.querySelectorAll<HTMLElement>("[data-unread]") ?? []),
    ];
    return whenSeen(ends, (seen) =>
      noteRead(seen.map(({ dataset }) => partAt(pieces, dataset.end))),
    );
  }, [pieces]);
  return (
    <section className="handoff-text" aria-label={label}>
      <pre dir="auto" ref={box}>
        {pieces.map(({ parts, isSaid, isConfirmed }, at) => (
          // The shade says who wrote it, and this is for those who don't see it.
          // biome-ignore lint/a11y/useSemanticElements: it is a run of letters in a text, and no set of fields.
          <span
            // biome-ignore lint/suspicious/noArrayIndexKey: they have no other name, and stand still.
            key={at}
            role="group"
            aria-label={isSaid ? TEXT.said : TEXT.ours}
            className={isSaid ? "handoff-said" : undefined}
          >
            {parts.map((part, nth) => {
              const isUnread = !isConfirmed && !read.has(part);
              return [
                part,
                <span
                  // biome-ignore lint/suspicious/noArrayIndexKey: the same.
                  key={nth}
                  className="handoff-end"
                  data-end={`${at} ${nth}`}
                  data-unread={isUnread || undefined}
                />,
              ];
            })}
          </span>
        ))}
      </pre>
    </section>
  );
}

function partAt(pieces: readonly Piece[], end = ""): string {
  const [at = 0, nth = 0] = end.split(" ").map(Number);
  return pieces[at]?.parts[nth] ?? "";
}

/** The user's own part of it, before the rest is there. */
export function TextSoFar({
  text,
  isComing,
  label,
}: {
  text: string;
  /** The rest is on its way, so there is room for it. */
  isComing: boolean;
  label: string;
}) {
  return (
    <section className="handoff-text" aria-label={label} aria-busy={isComing}>
      <pre dir="auto">
        {isComing && (
          <span className="handoff-place" aria-hidden="true">
            {PLACE}
          </span>
        )}
        <span className="handoff-said">{text}</span>
      </pre>
    </section>
  );
}
