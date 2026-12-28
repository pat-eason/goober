// The question at the end of a message, as an agent writes it. Only the engine
// says whether a message asks something. This takes the lines out of the text, so
// that the question can be shown in another way.

/** At the first column, with the question after it. */
const HEADER = "DECISION:";
const ANSWER = "- ";
/** What whoever asks would take. It is the last line, if there is one. */
const TAKE = "take:";
/** A list of tasks, also in a quote. With one the engine reads neither. */
const TASKS = /^(?:\s*>[\s>]*)?TASKS:\s*$/m;

export interface Asked {
  /** What the message says before the question. */
  before: string;
  question: string;
  answers: readonly string[];
  /** What the agent wrote about which one it would take, word for word. */
  take: string | undefined;
}

/** Whether `line` is one, or has only begun to be one when it is the `last`. */
const begins = (line: string, mark: string, isLast: boolean): boolean =>
  line.startsWith(mark) || (isLast && mark.startsWith(line));

/**
 * Undefined when there is any doubt where the question begins, or when something
 * would be left out by taking it from the text. The engine is stricter: whoever
 * asks has its word for it, or the text is still being written.
 */
export function partQuestion(text: string): Asked | undefined {
  const lines = text.split("\n");
  const isHeader = (line: string) => line.startsWith(HEADER);
  const at = lines.findIndex(isHeader);
  if (at === -1 || lines.findLastIndex(isHeader) !== at) return undefined;
  if (TASKS.test(text)) return undefined;
  const rest = lines.slice(at + 1).filter((line) => line.trim() !== "");
  const answers: string[] = [];
  let take: string | undefined;
  for (const [index, line] of rest.entries()) {
    const isLast = index === rest.length - 1;
    if (begins(line, ANSWER, isLast)) answers.push(line.slice(ANSWER.length));
    else if (!isLast || !begins(line, TAKE, true)) return undefined;
    else take = line.slice(TAKE.length).trim() || undefined;
  }
  return {
    before: lines.slice(0, at).join("\n"),
    question: (lines[at] ?? "").slice(HEADER.length).trim(),
    answers: answers.map((answer) => answer.trim()).filter(Boolean),
    take,
  };
}
