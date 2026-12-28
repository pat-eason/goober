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
export const planTip = (tasks: number, waiting: number): string => {
  const plan = `${tasks === 0 ? "No tasks" : tasksOf(tasks)} in this session's plan`;
  return waiting === 0
    ? plan
    : `${plan}, and ${suggestionsOf(waiting)} for you to look at`;
};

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

/** From the plan of one session to that of another, or to none. */
export const MOVE = {
  to: "Move to...",
  what: (number: number) => `Move ${numberOf(number)} to another plan`,
  from: (plan: string | undefined) =>
    plan === undefined ? "From no session to" : `From the plan of ${plan} to`,
  noSession: "No session",
  /** The engine takes nothing into the plan of a closed one. */
  onlyOpen: "Closed sessions aren't here. Open one again to move a task to it.",
  isIn: (number: number, plan: string | undefined) =>
    plan === undefined
      ? `${numberOf(number)} is in no plan now.`
      : `${numberOf(number)} is in the plan of ${plan} now.`,

  // It wasn't as it was on the page.
  wasMoved: (number: number, plan: string | undefined) =>
    plan === undefined
      ? `${numberOf(number)} is in no plan by now, so it wasn't moved.`
      : `${numberOf(number)} is in the plan of ${plan} by now, so it wasn't moved.`,
  wasChanged: (number: number) =>
    `${numberOf(number)} was changed in the meantime, so it wasn't moved. Look at it again.`,
  isClosed: (plan: string) =>
    `${plan} is closed by now, so nothing can go into its plan.`,
  unknown: "a session that isn't there any more",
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

/** What an agent suggests, under its message and in the plan. */
export const SUGGESTION = {
  // One line under the message.
  isComing: (agent: string) => `${agent} is writing down tasks for the plan.`,
  suggests: (agent: string, of: number) => `${agent} suggests ${tasksOf(of)}`,
  suggested: (agent: string, of: number, waiting: number) =>
    waiting === 0
      ? `${agent} suggested ${tasksOf(of)}`
      : `${agent} suggested ${tasksOf(of)}, and ${amount.format(waiting)} ${waiting === 1 ? "waits" : "wait"} for your yes`,
  nothingNew: (agent: string) => `${agent} suggested nothing new`,
  notTaken: (agent: string) =>
    `Goober couldn't take the tasks that ${agent} wrote`,
  repeated: (of: number) =>
    `${amount.format(of)} more ${of === 1 ? "is or was" : "are or were"} on the list already.`,
  unread: (of: number) =>
    `${several(of, "line isn't", "lines aren't")} in a form that Goober can read.`,
  noRoom: (of: number) =>
    `There was no room for ${amount.format(of)} more. Answer some that wait first.`,
  asWritten: "The list as it was written",
  onTheList: "On the list",
  offTheList: "Not on the list",
  toPlan: "Open the plan",

  // In the plan.
  title: "Suggestions",
  why: "Agents suggest these. Nothing is on the list until you add it.",
  wait: (of: number) =>
    `${suggestionsOf(of)} ${of === 1 ? "waits" : "wait"} for your yes`,

  // One of them.
  add: "Add",
  saveAndAdd: "Save and add",
  skip: "Skip",
  skipAll: "Skip all",
  isSkipped: `Skipped. Its words are kept in the plan, under "${OFF.title}".`,
  areSkipped: (of: number) =>
    `You skipped ${suggestionsOf(of)}. The words are kept in the plan, under "${OFF.title}".`,
  showAll: "Show all of it",
  addLater: "Add works once you have seen all of it.",
  isNamed: (number: number) =>
    `The agent named task ${numberOf(number)}, which can't be changed. So this would be a new task.`,
  isNamedElsewhere: (number: number) =>
    `The agent named task ${numberOf(number)}, which is in another plan. So this would be a new task here.`,

  // One that is about a task on the list.
  change: (number: number) => `Change ${numberOf(number)}`,
  replace: (number: number) => `Replace task ${numberOf(number)}`,
  isReplaced: (number: number) => `${numberOf(number)} says the new text now.`,
  takeOff: (number: number) => `Take ${numberOf(number)} off the list`,
  dropIt: (number: number) => `Drop task ${numberOf(number)}`,
  because: "Why",
  now: (field: string) => `${field} now`,
  after: (field: string) => `${field} with this change`,
  isSame: (field: string) => `${field}, not changed`,
  nothing: "Nothing.",
  hasMoved: (number: number) =>
    `${numberOf(number)} is in another plan now, so you can only skip this.`,
  isOver: (number: number) =>
    `${numberOf(number)} isn't to do any more, so you can only skip this.`,
  hasChanged: (number: number) =>
    `${numberOf(number)} was changed after the agent read it. What you see is what it says now.`,
} as const;

/** An agent compares the plan with what was said, when the user asks for it. */
export const CHECK = {
  ask: "Compare with the conversation",
  what: (agent: string) =>
    `${agent} reads the conversation and says what the list misses, what has changed and what can go. Nothing changes until you say so.`,
  go: (agent: string) => `Let ${agent} compare`,
  notNow: "Not now",
  atMost: "at most",
  unknown: "Goober doesn't know what it costs",
  onPlan: "one request to your plan",
  nobody: "No agent of this session can do it, because all are archived.",
  looking: "Looking up what it costs.",
  isGoingOn: (agent: string) =>
    `${agent} is comparing the list with the conversation. You can go on in the meantime.`,
  isRight: (agent: string) => `${agent} found nothing to change.`,
  isFound: (agent: string, of: number) =>
    `${agent} has ${suggestionsOf(of)} for this plan.`,
  brokeOff: (agent: string) =>
    `${agent} didn't get to the end, so nothing was taken from it.`,
  notDone: "Not compared.",
  orLater: "compare again once your plan has usage again",
  dearer:
    "By now this can cost more than you were shown, so nothing was sent. This is the new price.",
  close: "Close",
} as const;

/** In the settings of a project. */
export const SETTING = {
  name: "Collect task suggestions from agents",
  what: "When a message settles work, the agent ends it with the tasks that come of it. You add the ones that you want.",
  about: (dollars: string) =>
    `Changing this makes agents read their open conversations again once: about ${dollars}.`,
  /** `dollars` is what others than those on a plan cost, if there are any. */
  onPlan: (dollars: string | undefined) =>
    `Changing this makes agents read their open conversations again once: ${dollars === undefined ? "" : `about ${dollars}, and `}a little more of your plan.`,
  unknown:
    "Changing this makes agents read their open conversations again once. What that costs is unknown, because one of the models has no price.",
  nothing:
    "No agent has said anything in an open session here, so changing this makes nobody read again.",
  looking: "Looking up what a change costs.",
} as const;

/** What becomes of tasks when what was said is deleted for good. */
export const DELETED = {
  /** Of one message. */
  stay: (of: number) =>
    of === 1
      ? "The task that you added from it stays. You can delete that too, in the next step."
      : `The ${tasksOf(of)} that you added from it stay. You can delete those too, in the next step.`,
  go: (of: number) =>
    of === 1
      ? "One suggestion in it still waits for your yes. That one is deleted too."
      : `${suggestionsOf(of)} in it still wait for your yes. Those are deleted too.`,
  /** Of a whole session. */
  inPlan: (of: number) =>
    of === 1
      ? "The task in its plan stays, and is in no plan then."
      : `The ${tasksOf(of)} in its plan stay, and are in no plan then.`,
  waiting: (of: number) =>
    of === 1
      ? "One suggestion from it still waits for your yes. That one is deleted too."
      : `${suggestionsOf(of)} from it still wait for your yes. Those are deleted too.`,
  /** What can repeat what was deleted, one and several. */
  copies: [
    "task, with all that it ever said",
    "tasks, with all that they ever said",
  ],
} as const;

/** What becomes of the tasks that came up in a thread, before that ends. */
export const ENDED = {
  // It is let go.
  skipped: (of: number) =>
    of === 1
      ? "The task suggestion from it that still waits for your yes will be skipped."
      : `${amount.format(of)} task suggestions from it still wait for your yes, and will be skipped.`,
  setAside: (of: number) =>
    of === 1
      ? "The task that you added from it stays, set aside until you say what becomes of it."
      : `The ${tasksOf(of)} that you added from it stay, set aside until you say what becomes of them.`,
  /** Some are where the user moved them. */
  elsewhere: (of: number, all: number) => {
    const plan = "in this session's plan any more.";
    if (all === 1) return `It isn't ${plan}`;
    if (of === all) return `None of them is ${plan}`;
    return `${several(of, "of them isn't", "of them aren't")} ${plan}`;
  },

  // It comes back, or goes on in a session of its own.
  stay: (of: number) =>
    of === 1
      ? "The task that you added from it stays as it is."
      : `The ${tasksOf(of)} that you added from it stay as they are.`,
  wait: (of: number) =>
    of === 1
      ? "One suggestion from it still waits for your yes in the plan."
      : `${suggestionsOf(of)} from it still wait for your yes in the plan.`,
  startsEmpty: "The plan of the new session starts empty.",
} as const;

/** From a thread that was let go. */
export const ASIDE = {
  title: "Set aside",
  why: (of: number) =>
    of === 1
      ? "It came up in a thread that you let go."
      : "They came up in threads that you let go.",
  waits: (of: number) =>
    of === 1
      ? "It waits here until you say what becomes of it."
      : "They wait here until you say what becomes of them.",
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
