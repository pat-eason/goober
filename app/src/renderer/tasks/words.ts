// Everything that the screens of the tasks say. One word stands for one thing
// here, and a test reads this file for it:
//
// - An agent suggests a task. The user adds a suggestion, or skips it.
// - What is on the list is a task. The user drops one, or marks it done.
//
// Names and titles that go into a sentence come from `identifiers/names.tsx`,
// with marks that keep their direction to themselves.

export const NOUNS = ["task", "tasks"] as const;

export const tasksOf = (count: number): string =>
  `${count.toLocaleString("en")} ${count === 1 ? NOUNS[0] : NOUNS[1]}`;

export const suggestionsOf = (count: number): string =>
  `${count.toLocaleString("en")} ${count === 1 ? "suggestion" : "suggestions"}`;

export const EMPTY =
  "No tasks yet. Agents suggest them in the conversation and you add them, or you write one yourself.";

export const IN_ORDER = "In this order.";
export const ASKED = "Asked for";
export const LOOKING = "Looking for the tasks.";

/** In the header of a session, for its tooltip. */
export const planTip = (tasks: number, waiting: number): string =>
  waiting === 0
    ? `${tasksOf(tasks)} in this session's plan`
    : `${tasksOf(tasks)} in this session's plan, and ${suggestionsOf(waiting)} for you to look at`;
