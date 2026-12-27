// A name that is cut in its middle where there is no room for all of it, because
// the end of the name of a file says the most. All of it is in the tooltip.

import { useLayoutEffect, useRef } from "react";
import { marked } from "../identifiers/names.tsx";
import { closeGap } from "./gap.ts";
import { tailOf } from "./tail.ts";

/**
 * `of` is as it is on the drive. A screen reader gets it in one piece from
 * whatever this is in, or from here with `spoken`.
 */
export function Cut({
  of,
  tail,
  spoken = false,
  more,
}: {
  of: string;
  /** How much of the end stays, if that isn't the usual. */
  tail?: number;
  spoken?: boolean;
  /** What else the tooltip says, on a line of its own. */
  more?: string | undefined;
}) {
  const text = marked(of);
  const [start, end] = tailOf(text, tail);
  const first = useRef<HTMLSpanElement>(null);
  // Other words can be cut elsewhere, also when they are as wide as these.
  // biome-ignore lint/correctness/useExhaustiveDependencies: that is why they are here.
  useLayoutEffect(
    () => (first.current && end ? closeGap(first.current) : undefined),
    [start, end],
  );
  return (
    <bdi className="cut" title={more ? `${text}\n${more}` : text}>
      {spoken && <span className="unseen">{text}</span>}
      <span ref={first} className="cut-start" aria-hidden={spoken || undefined}>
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
