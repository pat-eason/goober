// A name that is cut in its middle where there is no room for all of it, because
// the end of the name of a file says the most. All of it is in the tooltip.

import { marked } from "../identifiers/names.tsx";
import { tailOf } from "./tail.ts";

/**
 * `of` is as it is on the drive. A screen reader gets it in one piece from
 * whatever this is in, or from here with `spoken`.
 */
export function Cut({
  of,
  tail,
  spoken = false,
}: {
  of: string;
  /** How much of the end stays, if that isn't the usual. */
  tail?: number;
  spoken?: boolean;
}) {
  const text = marked(of);
  const [start, end] = tailOf(text, tail);
  return (
    <bdi className="cut" title={text}>
      {spoken && <span className="unseen">{text}</span>}
      <span className="cut-start" aria-hidden={spoken || undefined}>
        {start}
      </span>
      {end !== "" && (
        <span className="cut-end" aria-hidden={spoken || undefined}>
          {end}
        </span>
      )}
    </bdi>
  );
}
