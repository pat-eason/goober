import type { MarkedText } from "@goober/protocol";
import type { ReactNode } from "react";
import { Plain } from "../chat/text/text.tsx";

/**
 * A text with the letters that match. All of it is somebody's text: it never
 * becomes markup, and what cannot be seen in it is shown as what it is.
 */
export function Marked({ of: { text, marks } }: { of: MarkedText }) {
  const parts: ReactNode[] = [];
  let from = 0;
  for (const { start, end } of marks) {
    parts.push(
      <Plain key={from}>{text.slice(from, start)}</Plain>,
      <mark key={`mark ${start}`}>
        <Plain>{text.slice(start, end)}</Plain>
      </mark>,
    );
    from = end;
  }
  return (
    <bdi>
      {parts}
      <Plain>{text.slice(from)}</Plain>
    </bdi>
  );
}
