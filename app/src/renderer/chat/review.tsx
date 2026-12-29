// Comments on a change, as agents have got them. The text is shown as it was sent:
// what is in it comes from files as well, and nobody has written that for a page.

import { Plain } from "./text/text.tsx";

/** With each line that is quoted, which the engine marks with a bar. */
const linesOf = (text: string) => text.split(/(?<=\n)/);

export function ReviewText({ text }: { text: string }) {
  return (
    <p className="as-written">
      {linesOf(text).map((line, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: a text that was sent stays as it is.
        <span key={at} className={line.startsWith("|") ? "quoted" : undefined}>
          <Plain>{line}</Plain>
        </span>
      ))}
    </p>
  );
}
