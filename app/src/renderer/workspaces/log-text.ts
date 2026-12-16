// What a setup command printed, as plain text.
//
// It can hold anything: the output of scripts that somebody else wrote, with
// sequences that would move a cursor, hide what was there, ask the terminal
// something or name a link. It is not shown in a terminal, because nobody can
// type into it. So all of that is taken out, and what is left is text.

/**
 * Sequences for a terminal. First those to the window: titles, the clipboard,
 * links. They end with a bell or `ESC \`, and one without an end takes no more
 * than its line with it. The last one is whatever else begins like one.
 */
const SEQUENCES = [
  // biome-ignore lint/suspicious/noControlCharactersInRegex: made of those.
  /(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c\n]*(?:\x07|\x1b\\|\x9c|$)/g,
  // biome-ignore lint/suspicious/noControlCharactersInRegex: made of those.
  /(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]?/g,
  // biome-ignore lint/suspicious/noControlCharactersInRegex: made of those.
  /\x1b[ -/]*[0-~]?/g,
];

/** What nobody would see, or what reorders the text around it. */
const HIDDEN =
  /[[\p{Cc}--[\t\n]]\p{Bidi_Control}\u{200B}\u{2060}-\u{2064}\u{FEFF}\u{E0000}-\u{E007F}]/gv;

/** A line that was written over, such as a progress bar, as it was at the end. */
function lastOf(line: string): string {
  if (!line.includes("\r")) return line;
  return line.split("\r").findLast((part) => part !== "") ?? "";
}

/** Characters that were taken back with a backspace. */
function withoutTakenBack(line: string): string {
  if (!line.includes("\b")) return line;
  const kept: string[] = [];
  for (const each of line)
    if (each === "\b") kept.pop();
    else kept.push(each);
  return kept.join("");
}

/** `text` is all of the log so far, because a sequence can be cut in two. */
export function plainLog(text: string): string {
  const plain = SEQUENCES.reduce(
    (text, each) => text.replaceAll(each, ""),
    text,
  );
  return plain
    .replaceAll("\r\n", "\n")
    .split("\n")
    .map((line) => withoutTakenBack(lastOf(line)))
    .join("\n")
    .replace(
      HIDDEN,
      (each) =>
        `[U+${(each.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}]`,
    );
}

/** The last lines, and how many come before them. */
export function endOf(
  text: string,
  lines: number,
): { shown: string; before: number } {
  let at = text.endsWith("\n") ? text.length - 1 : text.length;
  for (let found = 0; found < lines; found++) {
    at = text.lastIndexOf("\n", at - 1);
    if (at < 0) return { shown: text, before: 0 };
  }
  const before = text.slice(0, at + 1);
  return { shown: text.slice(at + 1), before: before.split("\n").length - 1 };
}
