// Everything that the screens of the tasks say. One word stands for one thing
// here, and words.test.ts looks after it:
//
// - An agent suggests a task. The user adds a suggestion, or skips it.
// - What is on the list is a task. The user drops one, or marks it done. No
//   tool and no agent does, so nothing here says that one was.
//
// Names and titles that go into a sentence come from `identifiers/names.tsx`,
// with marks that keep their direction to themselves.

import { TASK_LIMITS } from "@goober/protocol";

const amount = new Intl.NumberFormat("en");
const and = new Intl.ListFormat("en");

const several = (of: number, one: string, many: string): string =>
  `${amount.format(of)} ${of === 1 ? one : many}`;

export const NOUNS = ["task", "tasks"] as const;

export const tasksOf = (of: number): string => several(of, ...NOUNS);

export const suggestionsOf = (of: number): string =>
  several(of, "suggestion", "suggestions");

/** What people call one of them. */
export const numberOf = (number: number): string => `#${number}`;

/** In the header of a session, and more of it in the tooltip. */
export const PLAN = "Plan";
export const planTip = (tasks: number, waiting: number): string =>
  waiting === 0
    ? `${tasksOf(tasks)} in this session's plan`
    : `${tasksOf(tasks)} in this session's plan, and ${suggestionsOf(waiting)} for you to look at`;

export const MOST = {
  title: TASK_LIMITS.title,
  details: TASK_LIMITS.details,
  doneWhen: TASK_LIMITS.doneWhen,
} as const;

/** Tasks that were dropped, and suggestions that were skipped. */
export const OFF = {
  title: "Off the list",
  why: "Tasks that you dropped, and suggestions that were skipped. One that you add again gets a new number.",
  add: "Add again",
  isAdded: (number: number) => `It is on the list again, as #${number}.`,
} as const;

export const TASK = {
  looking: "Looking for the tasks.",
  inOrder: "In this order.",
  empty:
    "No tasks yet. Agents suggest them in the conversation and you add them, or you write one yourself.",
  emptyClosed: "There is no task in this plan.",
  asked: "Asked for",
  markedDone: (when: string) => `Marked done ${when}`,

  // What a row says below its title.
  noDoneWhen: "No one wrote when this is done",
  after: (all: readonly string[]) => `After ${and.format(all)}`,
  elsewhere: (number: number) => `${numberOf(number)} in another plan`,
  isElsewhere: "In another plan",
  from: (place: string) => `From ${place}`,
  inPlanOf: (session: string) => `In the plan of ${session}`,

  // An opened one.
  details: "Details",
  doneWhen: "Done when",
  addedByYou: "Added by you.",
  changedByYou: (place: string) =>
    `Suggested in ${place}, and changed by you since.`,
  suggestedBy: (agent: string, place: string) =>
    `Suggested by ${agent} in ${place}.`,
  comparedBy: (agent: string, place: string) =>
    `Suggested by ${agent}, who compared the list with ${place}.`,
  messageGone: "The message was deleted for good.",
  seeMessage: "See the message",
  hidden:
    "Some characters in it can't be seen, or show the text in another order. They are written out, as in <U+202E>.",
  sameTitle: (numbers: readonly number[]) =>
    `${and.format(numbers.map(numberOf))} ${numbers.length === 1 ? "has" : "have"} the same title.`,
  similarTitle: (numbers: readonly number[]) =>
    `The title of ${and.format(numbers.map(numberOf))} looks the same and isn't. Make sure that you mean this one.`,

  // What the user does with one.
  add: "Add a task",
  markDone: "Mark done",
  edit: "Edit",
  drop: "Drop",
  more: (number: number) => `More for ${numberOf(number)}`,
  openAgain: "Open again",
  isDone: (number: number) => `You marked ${numberOf(number)} done.`,
  isDropped: (number: number) =>
    `You dropped ${numberOf(number)}. Its words are kept under "${OFF.title}".`,
  isOpenAgain: (number: number) => `${numberOf(number)} is open again.`,

  // Its place in the list.
  up: "Move up",
  down: "Move down",
  toTop: "Move to the top",
  toEnd: "Move to the end",
  drag: "Drag to change the order",
  isIn: (number: number, place: number, of: number) =>
    `${numberOf(number)} is in place ${place} of ${of}.`,
  notMoved: "Not moved.",
  wrongSide: (later: number, earlier: number) =>
    `${numberOf(later)} comes after ${numberOf(earlier)}, so it has to stay below it.`,

  // What it comes after.
  comesAfter: "Comes after...",
  setAfter: "Say what it comes after",
  changeAfter: "Change what it comes after",
  whatAfter: (number: number) => `${numberOf(number)} comes after`,
  onlyAbove:
    "You can choose from the tasks above it. For any other, move this one down first.",
  close: "Close",

  // Other texts that it had.
  before: "What it said before",
  by: (author: string, when: string) => `${author}, ${when}`,
  you: "You",
  writeAgain: "Edit with these words",
} as const;

/** The fields in which one is written. */
export const FORM = {
  fresh: "New task",
  change: (number: number) => `Change ${numberOf(number)}`,
  title: "Title",
  details: "Details",
  doneWhen: "Done when",
  doneWhenNote: "How somebody can see that it's done.",
  withMore: "Add details",
  add: "Add",
  save: "Save",
  saveAndOpen: "Save and open again",
  cancel: "Cancel",
  wasAsked:
    "A coding tool was asked for this and doesn't hear of a change. Saving opens the task again.",
  notAdded: "Not added.",
  notSaved: "Not saved.",
  isAdded: (number: number) => `${numberOf(number)} is on the list.`,
  isSaved: (number: number) => `${numberOf(number)} is saved.`,
  empty: "It needs a title.",
  tooLong: (most: number, length: number) =>
    `There is room for ${amount.format(most)} characters, and this has ${amount.format(length)}.`,
  isGone: "What you wrote is gone.",

  // Somebody else was faster.
  changed: (number: number) =>
    `${numberOf(number)} was changed while you were writing. It says this now:`,
  keepMine: "Keep what I wrote",
  takeTheirs: "Take what it says now",
  chooseFirst: "You can save once you have chosen one of the two.",
  movedTo: (number: number, plan: string) =>
    `${numberOf(number)} is in the plan of ${plan} now. You were changing it, and this is what you wrote.`,
  movedOut: (number: number) =>
    `${numberOf(number)} is in no plan now. You were changing it, and this is what you wrote.`,
  leftTheList: (number: number) =>
    `${numberOf(number)} isn't on the list any more. You were changing it, and this is what you wrote.`,
  addAsNew: "Add as a new task",
  discard: "Discard",
} as const;

/** From a thread that was let go. */
export const ASIDE = {
  title: "Set aside",
  why: "The thread that they came up in was let go. They wait here until you say what becomes of them.",
  keep: "Keep on the list",
  isKept: (number: number) => `${numberOf(number)} is on the list again.`,
} as const;

export const DONE = {
  title: "Marked done",
  more: "Show more",
} as const;

/** What the engine refuses for reasons that only this screen can name. */
export const REFUSED = {
  limit: (undone: string, project: string, tasks: number) =>
    `${undone} ${project} has ${tasksOf(tasks)} that aren't done, and there is no room for more. Mark some done, or drop what you don't need.`,
  everything: "Everything in this project",
  closed:
    "This session is closed, so nothing can go into its plan. Open the session again first.",
} as const;
