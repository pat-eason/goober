// What somebody else wrote: an agent, a coding tool, a file. It is shown as it
// is, as text and nothing else: no formatting, no address that can be clicked,
// and what can't be seen is written out. A frame keeps it apart from what Goober
// says, so that nobody takes one for the other.

import { Coded } from "../chat/text/text.tsx";
import { unhidden } from "../shell/hidden.ts";

export function Quote({
  text,
  isCode = false,
}: {
  text: string;
  /** Something that a program reads, such as a command. */
  isCode?: boolean;
}) {
  return (
    <blockquote className="waiting-quote" data-code={isCode || undefined}>
      <Words of={text} />
    </blockquote>
  );
}

/** The same within something that says already whose it is. */
export const Words = ({ of }: { of: string }) => (
  <bdi className="waiting-words">{unhidden(of)}</bdi>
);

/** What an agent asks or suggests, where only code looks different. */
export const Said = ({ of }: { of: string }) => (
  <bdi className="waiting-words">
    <Coded>{of}</Coded>
  </bdi>
);
