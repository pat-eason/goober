// What the coding tool gets, to the letter: the text of the preview as plain
// text, with what somebody wrote darker than the lines that Goober puts around it.
// Nothing here is a link, and nothing is folded away. A plan document that the user has
// read before is all there too, in a part that scrolls by itself: so the lines after it
// are near, and nobody has to go through it again to get to Start.

import type { Piece } from "./data/pieces.ts";
import { useSeen } from "./seen.ts";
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
}: {
  pieces: readonly Piece[];
  /** Undefined once it was sent. Then nothing waits for it to be read. */
  read?: ReadonlySet<string>;
  /** These parts were on the screen, each to its end. */
  noteRead?: (parts: readonly string[]) => void;
}) {
  const box = useSeen<HTMLPreElement>(pieces, (ends) =>
    noteRead?.(ends.map((end) => partAt(pieces, end))),
  );
  return (
    <pre className="handoff-text" dir="auto" ref={box}>
      {pieces.map(({ parts, isSaid, isConfirmed, isDocument }, at) => {
        const wasRead = isDocument && isConfirmed && read !== undefined;
        return (
          // The shade says who wrote it, and this is for those who don't see it.
          // biome-ignore lint/a11y/useSemanticElements: it is a run of letters in a text, and no set of fields.
          <span
            // biome-ignore lint/suspicious/noArrayIndexKey: they have no other name, and stand still.
            key={at}
            role="group"
            aria-label={isSaid ? TEXT.said : TEXT.ours}
            className={isSaid ? "handoff-said" : undefined}
            data-read={wasRead || undefined}
            // It scrolls, so the keyboard has to get there.
            tabIndex={wasRead ? 0 : undefined}
          >
            {parts.map((part, nth) => {
              const isUnread = !isConfirmed && read?.has(part) === false;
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
        );
      })}
    </pre>
  );
}

function partAt(pieces: readonly Piece[], end: string): string {
  const [at = 0, nth = 0] = end.split(" ").map(Number);
  return pieces[at]?.parts[nth] ?? "";
}

/** The user's own part of it, before the rest is there. */
export function TextSoFar({
  text,
  isComing,
}: {
  text: string;
  /** The rest is on its way, so there is room for it. */
  isComing: boolean;
}) {
  return (
    <pre className="handoff-text" dir="auto" aria-busy={isComing}>
      {isComing && (
        <span className="handoff-place" aria-hidden="true">
          {PLACE}
        </span>
      )}
      <span className="handoff-said">{text}</span>
    </pre>
  );
}
