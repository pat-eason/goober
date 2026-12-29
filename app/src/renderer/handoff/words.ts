// What Goober says between a conversation and a coding tool at work. Each sentence
// takes the name of the tool from tools/names.ts.
//
// Goober knows what it gave to a tool, and whether the program runs. It never
// says that something is done, understood or safe.

import type {
  CodingRun,
  Cost,
  DraftTakenOff,
  HandoffFolder,
  HandoffPreview,
  NotInBuild,
  OutsideScope,
  ReviewReason,
  RunKickoff,
  WhyNotInBuild,
  WorkNumbers,
  WrittenOut,
} from "@goober/protocol";
import { atWords } from "../home/when.ts";
import { marked, written } from "../identifiers/names.tsx";
import type { doing } from "../running/words.ts";
import { roundDollars, spentDollars } from "../settings/money.ts";
import { momentOf } from "../tasks/when.ts";
import { numberOf, suggestionsOf, tasksOf } from "../tasks/words.ts";
import { nameOf } from "../tools/names.ts";
import { files } from "../work/words.ts";

const and = new Intl.ListFormat("en");

/** "is" or "are". */
const be = (of: number): string => (of === 1 ? "is" : "are");
/** "it" or "them". */
const it = (of: number): string => (of === 1 ? "it" : "them");

// The ways to the page -----------------------------------------------------------

export const FROM_MESSAGE = "Hand off from this message";

/** What is left of the button in a narrow header. */
export const HAND_OFF = "Hand off";
/** The rest of it. Undefined for when Goober doesn't know of a tool yet. */
export const toTool = (tool: string | undefined): string =>
  tool === undefined ? "to a coding tool" : `to ${nameOf(tool)}`;
/** On a button that leads to the page. */
export const handOffTo = (tool: string | undefined): string =>
  `${HAND_OFF} ${toTool(tool)}`;
/** Beside it, for the other tool. */
export const instead = (tool: string): string => `${nameOf(tool)} instead`;
export const BEFORE = "You read what it gets before it starts.";

// The page -----------------------------------------------------------------------

export const PAGE = {
  back: "Back to the plan",
  lead: "This is all of it, word for word. Goober wrote the gray lines.",
  /** While there is only the user's part of it. */
  leadSoFar:
    "Goober adds a few lines to this. You see them before anything starts.",
  leadOfTasks: "First the tasks. After that you see all of it, word for word.",
  text: "What it gets",
  edit: "Edit",
  editBackground: "Edit the background",
  retry: "Try again",
  field: "What should be done",
  empty: "Say what should be done, as you would to a colleague.",
  undo: "Undo my changes",
} as const;

// A plan document in it ------------------------------------------------------------

/** On the button beside "Edit" of a plan document, in parts for a narrow one. */
export const HAND_OFF_THIS = "this plan";
/** In place of all that, while a tool is at work on it. */
export const HAND_OFF_AGAIN = "Hand off again";

/** What a tool does with a plan that it was handed, at the top of that plan. */
export function atWork({
  tool,
  does,
  tasks,
  hasDocument,
  since,
  now,
  changed,
}: {
  tool: string;
  does: ReturnType<typeof doing>;
  /** So many it was asked for. */
  tasks: number;
  hasDocument: boolean;
  /** When it was started, and what time it is. */
  since: number;
  now: number;
  /** In its folder. Undefined when nobody knows. */
  changed: Pick<WorkNumbers, "files" | "is_all"> | undefined;
}): string {
  const name = nameOf(tool);
  const at = atWords(since, now);
  const what =
    tasks > 0 ? tasksOf(tasks) : hasDocument ? HAND_OFF_THIS : undefined;
  switch (does) {
    case "starting":
      return `${name} is starting${what === undefined ? "" : ` with ${what}`}.`;
    case "working":
    case "working_background":
      return `${name} is ${what === undefined ? "at work" : `working on ${what}`}, since ${at.replace(/^at /, "")}.`;
    case "needs_you":
      return `${name} is asking you something.`;
    case "may_wait":
      return `${name} may be waiting for you.`;
    case "done": {
      // It has said so. Whether that is so is for the user to see.
      const said = `${name} says that it is done`;
      if (changed === undefined) return `${said}.`;
      return changed.files === 0
        ? `${said}. No file has changed.`
        : `${said}: ${files(changed.files, changed.is_all)} changed.`;
    }
    case "errored":
      return `${name} was stopped by an error.`;
    case "idle":
      return `${name} is ready for you.`;
    default:
      return `${name} was started ${what === undefined ? "" : `with ${what} `}${at}.`;
  }
}

const linesWords = (added: number, gone: number): string => {
  const of = (count: number, noun: string) =>
    `${count.toLocaleString("en")}${noun} ${be(count)}`;
  if (gone === 0) return `${of(added, added === 1 ? " line" : " lines")} new`;
  if (added === 0) return `${of(gone, gone === 1 ? " line" : " lines")} gone`;
  return `${of(added, added === 1 ? " line" : " lines")} new and ${of(gone, "")} gone`;
};

export const DOCUMENT = {
  use: "Use the plan document",
  /** With several it leads to their names. */
  useOne: "Use a plan document",
  version: (version: number) => `version ${version.toLocaleString("en")}`,
  edit: "Edit the document",
  without: "Go on without it",

  /** What the user has read of it. They said so, or they have handed it off. */
  unread: "You haven't marked this as read yet.",
  /** There is nothing to mark for whoever wrote it, and the plan has no button for it. */
  own: "The last change in it is yours.",
  isRead: "You have read this version.",
  wasHandedOff: "You have handed off this version before.",
  since: (version: number, isRead: boolean) =>
    `version ${version.toLocaleString("en")}, which you ${isRead ? "have read" : "handed off"}`,
  isNew: (added: number, gone: number, since: string) =>
    `${linesWords(added, gone)} since ${since}.`,
  same: (since: string) => `The text is the same as in ${since}.`,
  title: "The title was",
  /** On the lines, for whoever doesn't see their color and their sign. */
  added: "New",
  removed: "Gone",
  /** Changes that somebody has suggested and nobody has taken. */
  waiting: (of: number) =>
    of === 1
      ? "A suggested change waits in it for you. It isn't part of this."
      : `${of.toLocaleString("en")} suggested changes wait in it for you. They aren't part of this.`,
} as const;

/** Undefined for when there is none on this Mac. */
export const pageTitle = (tool: string | undefined): string =>
  `Check what ${tool === undefined ? "your coding tool" : nameOf(tool)} gets`;

/** Who wrote which lines of the text, for somebody who has it read out. */
export const TEXT = {
  ours: "From Goober",
  said: "From you or an agent",
} as const;

/** Where the text was taken from, above it. */
export const FROM = {
  /** Above a choice, when there is more than one place. */
  source: "Taken from",
  conversation: "The conversation",
  /** `who` can be "you". With a place it was said in a thread. */
  said: (who: string, place: string | undefined) =>
    `This is what ${who} said${place === undefined ? "" : ` in ${place}`}.`,
  isChanged: "You have changed it.",
  own: "You wrote this yourself.",
  /** The user came from another message, and has a text of their own here. */
  offered:
    "You came from another message. This is still the text that you wrote.",
  /** The same when an agent wrote it, and the user has not changed it. */
  offeredOver: (name: string) =>
    `You came from another message. This is still the text from ${name}.`,
  take: "Use the message instead",
  keep: "Keep my text",
} as const;

export const FACTS = {
  title: "What starts",
  tool: "Coding tool",
  noTool: "None on this Mac",
  folder: "Folder",
  branch: "Branch",
  noBranch: "None",
  version: "Version",
  size: "Length",
  tasks: "Tasks",
  /** Beside one that says something else than a moment ago. */
  isChanged: "Changed",
  reports: "Turn on reporting",
} as const;

/** What the engine notes, for people. One that is not here says it itself. */
export const NOTES: Readonly<Record<string, (tool: string) => string>> = {
  hooks_not_trusted: (tool) =>
    `${nameOf(tool)} doesn't report to Goober yet. It works all the same, but Goober can't tell you when it needs you.`,
};

// The bar at the end ---------------------------------------------------------------

export const start = (tool: string): string => `Start ${nameOf(tool)}`;
export const show = (tool: string): string => `Show ${nameOf(tool)}`;
export const take = (tool: string): string => `Use ${nameOf(tool)}`;

/** The end of a path, for a sentence. All of the path goes with it: see bar.tsx. */
export const nameOfFolder = ({ name }: HandoffFolder): string =>
  marked(written(name));

/** Beside the button, once it can be pressed. The folder is between the two. */
export const STARTS_IN = "It starts in the folder";
export const onBranch = ({ branch }: HandoffFolder): string =>
  branch === null ? "." : `, on the branch ${marked(branch)}.`;

/** Leads on, while some of it was not on the screen yet. */
export const READ_ON = "Read on";

export const BAR = {
  label: "Next step",
  waits: "Nothing has started yet.",
  below: "The text goes on below.",
  early: "That was too soon to count, so nothing was started. Press it again.",
  noEngine: "Goober is waiting for its engine. You can go on once it is there.",
  lost: "The connection to Goober's engine was lost right after your click. Goober is finding out whether it started.",

  // While the user writes.
  writing: "Write what should be done.",
  written: "After that you see all of what it gets.",
  done: "Done writing",

  // When there can be no start.
  cannot: "Nothing can start yet.",
  edit: "Edit the text",
  look: "Look again",
  getTool: "Get a coding tool",
  /** One is there, and it can't be used as it is. */
  tools: "Go to the coding tools",
  project: "Go to the project",
  projectSettings: "Project settings",
  openSession: "Open the session",
  withoutThread: "Go on without the thread",
  editDocument: "Edit the document",
  withoutDocument: "Go on without it",
  check: "Look at the tasks",
} as const;

export const asking = (tool: string, isSlow: boolean): string =>
  isSlow
    ? `Still asking ${nameOf(tool)} for its version. The first time can take a while.`
    : `Asking ${nameOf(tool)} for its version.`;

export const starting = (tool: string): string => `Starting ${nameOf(tool)}.`;

/** Above what is different, or what went wrong. */
export const NEWS = {
  /** After a click on Start. */
  nothing: "Nothing was started.",
  /** Before one. */
  different: "Something is different now.",
  /** Only when the text is another one. What was read of it still counts. */
  again: "Read what is new in the text before you start.",
  added: (of: number) =>
    of === 1
      ? "A task was added since you looked."
      : `${tasksOf(of)} were added since you looked.`,
  lost: "The connection to Goober's engine was lost, and nothing runs because of that click.",
} as const;

/** Decisions that came after what the user read. The tool doesn't know of them. */
export const notTold = (tool: string, questions: readonly string[]): string =>
  `${nameOf(tool)} wasn't told of ${and.format(questions.map((each) => `"${each}"`))}, which came up while it started.`;

// Another build in the folder --------------------------------------------------------

export const RUNNING = {
  title: (tool: string) => `${nameOf(tool)} already works in this folder.`,
  one: "Only one can at a time, so that they don't write over each other.",
  /** In the place of the name of a session. */
  gone: "a session that isn't there any more",
} as const;

/** `from` is the session, as a sentence has it. Undefined for the one here. */
export const workingSince = (
  { created_at: then }: Pick<CodingRun, "created_at">,
  from: string | undefined,
  now: number,
): string =>
  `It was started ${momentOf(then, now)}${from === undefined ? "" : `, from ${from}`}.`;

// Open tasks ---------------------------------------------------------------------------

/** Without a background. So many documents are in the plan. */
export const onlyTasks = (documents: number): string =>
  `It gets only the tasks and what is decided in the plan${documents === 0 ? "" : documents === 1 ? ", and not the plan document" : ", and none of the plan documents"}.`;

export const TASKS = {
  title: (of: number) => `${tasksOf(of)} ${be(of)} open.`,
  words: (of: number) =>
    `Check ${it(of)}, or go on without ${it(of)} and ${of === 1 ? "it stays" : "they stay"} on the list.`,
  looking: "Looking for the tasks.",
  confirm: (of: number) => `Confirm ${tasksOf(of)}`,
  without: (of: number) => `Go on without ${it(of)}`,
  /** There are others that stay in it. */
  someOut: (of: number) =>
    `You have left out ${of} of them. ${of === 1 ? "It stays" : "They stay"} on the list.`,
  allOut: "You have left out all of them, so there is nothing to confirm.",
  tooLarge:
    "These are more words than a coding tool can be started with. Leave some of the tasks out.",
  again: "See them",
  /** After a click on Confirm that came too late. What is different follows. */
  notConfirmed: "Nothing was confirmed.",
  early:
    "That was too soon to count, so nothing was confirmed. Press it again.",
  readNew: "Read what is new before you confirm.",
  /** Nothing is different. The check was over, or the engine has started anew. */
  sameAgain: (of: number) =>
    `Goober had to look at ${it(of)} once more, and ${of === 1 ? "it is" : "they are"} the same. Confirm ${it(of)} again.`,

  // Each of them.
  heading: (of: number) => (of === 1 ? "This task" : `These ${of} tasks`),
  inOrder: (of: number) =>
    of === 1
      ? "With every word that is here."
      : "In this order, with every word that is here.",
  isNew: "New",
  isChanged: "Changed",
  notNow: "Not this time",
  notNowOf: (number: number) => `Not this time: ${numberOf(number)}`,
  putBack: "Include it",
  putBackOf: (number: number) => `Include it: ${numberOf(number)}`,
  leftOut: "Not this time",
  staysOpen: "These stay on the list.",

  // What isn't in it.
  setAside: (of: number) =>
    `${tasksOf(of)} from a thread that was let go ${be(of)} not in it.`,
  waiting: (of: number) =>
    `${suggestionsOf(of)} in the plan ${of === 1 ? "waits" : "wait"} for you, and ${be(of)} not in it.`,

  // The text beside them.
  background: "Background",
  /** Whoever has a document in the plan could think that the tool gets it. */
  noBackground: (documents: number) => `None. ${onlyTasks(documents)}`,
  /** The same as in the plan, where there is no text yet. */
  ownBackground: "Write it yourself",
} as const;

/** Another tool was chosen since. What the user confirms is for one of them. */
export const confirmedBefore = (
  before: string,
  tool: string,
  of: number,
): string =>
  `You confirmed ${it(of)} for ${nameOf(before)}. Confirm ${it(of)} once more for ${nameOf(tool)}.`;

/** Below the facts: which of what it gets an agent wrote after reading files. */
export const afterReading = (
  tasks: readonly number[],
  questions: readonly string[],
): string => {
  const all = [
    ...tasks.map(numberOf),
    ...questions.map((question) => `"${question}"`),
  ];
  return `${and.format(all)} ${all.length === 1 ? "was" : "were"} written after reading files.`;
};

/** Among the facts. */
export function tasksIn(tasks: number, left: number): string {
  if (tasks > 0)
    return left === 0 ? tasksOf(tasks) : `${tasksOf(tasks)}. ${left} left out.`;
  return `None. ${tasksOf(left)} left out.`;
}

const PLACES: Readonly<Record<WhyNotInBuild, string>> = {
  left_out: "is left out",
  set_aside: "is from a thread that was let go",
  other_plan: "is in another plan",
  no_plan: "is in no plan",
  asked: "was asked for before, and nobody has marked it done",
};

/** A task that this one builds on. The tool isn't told of it. */
export const comesAfter = ({ number, why }: NotInBuild): string =>
  `It comes after ${numberOf(number)}, which ${PLACES[why]}.`;

export function outside({ other_sessions, no_session }: OutsideScope): string {
  const places = [
    other_sessions > 0 && `${tasksOf(other_sessions)} in other sessions`,
    no_session > 0 && `${tasksOf(no_session)} in no session`,
  ].filter((it) => it !== false);
  return places.length === 0
    ? ""
    : `The project also has ${and.format(places)}. They are not in it.`;
}

/** Those that nobody has answered. */
export const DECISIONS = {
  title: (of: number) =>
    `${of.toLocaleString("en")} ${of === 1 ? "decision is" : "decisions are"} still open.`,
  told: (tool: string | undefined) =>
    `${tool === undefined ? "Your coding tool" : nameOf(tool)} is told to ask you and not to choose.`,
} as const;

// To read it again ---------------------------------------------------------------------------

const decisionsOf = (of: number): string =>
  `${of.toLocaleString("en")} ${of === 1 ? "decision" : "decisions"}`;

export const ASKED = {
  /** Above those that one tool got before the last one. */
  before: "What it was asked for before",

  /** Above those that were started from a plan. */
  title: "Handed off",
  all: (of: number) => `Show all ${of.toLocaleString("en")}`,
  looking: "Looking for what it was asked for.",
  /** There is nothing to read about these. */
  gone: "This one isn't there any more, and what it was asked for went with it.",
  nothing:
    "Nothing was handed off to this one. What it should do was typed into its terminal.",

  tasks: (of: number) => `Asked for ${tasksOf(of)}`,
  decisions: (of: number) => `Told of ${decisionsOf(of)}`,
  /** Its name and its version follow. */
  document: "It was given the plan document",
  whole: "The whole text",
  someDeleted: "Some of it was deleted for good since, and it says where.",
  /** In the place of one of these. */
  deleted: "This text was deleted for good.",
  notWhole:
    "Goober can't show the whole text of this one word for word. The tasks and decisions are here as they were then. If it was given a background, that is missing.",

  // What became of each since.
  isDone: "You marked it done.",
  isOpen: "It is open again.",
  isDropped: "You dropped it since.",
  saysMore: "Its words were changed since. Here it says what it said then.",
  wasOpen: "It was open then, so the tool was told to ask you.",
  decidedSince: "You have decided it since:",
  changedTo: "You have changed it since, to:",
  hasChanged: "It has changed since.",

  /** The engine ended while it started, and the tasks were left as they were. */
  unknown:
    "Goober can't tell whether it began, because its engine ended meanwhile. The tasks stayed open.",
} as const;

/** In a list, for each of them. */
export const toolAt = (
  { tool }: Pick<CodingRun, "tool">,
  at: number,
  now: number,
): string => `${nameOf(tool)}, ${momentOf(at, now)}`;

/** What was in it, in a few words. */
export function askedFor(
  tasks: number,
  decisions: number,
  hasDocument = false,
): string {
  const parts = [
    hasDocument && "The plan document",
    tasks > 0 && tasksOf(tasks),
    decisions > 0 && decisionsOf(decisions),
  ].filter((it) => it !== false);
  return parts.length === 0 ? "Without any task." : `${and.format(parts)}.`;
}

/**
 * What was in the plan and not in it. Undefined when nothing was. `isSent`: it was open
 * already, and wasn't started with this.
 */
export function startedWithout(
  { skipped, left_out: left }: Pick<RunKickoff, "skipped" | "left_out">,
  isSent = false,
): string | undefined {
  const it = isSent ? "It got this" : "It was started";
  if (skipped) return `${it} without a task list.`;
  if (left === 0) return undefined;
  return `${it} without ${left === 1 ? "one open task" : `${left} open tasks`} of the plan. ${left === 1 ? "It" : "They"} stayed on the list.`;
}

/** On a task: which builds had it. */
export const ofTask = (
  { tool }: Pick<CodingRun, "tool">,
  at: number,
  now: number,
): string => `${nameOf(tool)} was asked for this ${momentOf(at, now)}.`;

// About the text --------------------------------------------------------------------------

const KB = 1024;
const inKb = (bytes: number): string =>
  Math.max(1, Math.ceil(bytes / KB)).toLocaleString("en");

/** How much of the room it takes. */
export const sizeOf = ({
  size,
  limit,
}: Pick<HandoffPreview, "size" | "limit">): string =>
  `${inKb(size)} KB of ${inKb(limit)} KB`;

/** The character that `<U+0040>` stands for. */
const characterOf = ({ shown }: WrittenOut): string =>
  String.fromCodePoint(Number.parseInt(shown.slice(3, -1), 16));

/** Why some of the text looks as it does. One sentence for each reason. */
export function writtenOutWords(
  tool: string,
  all: readonly WrittenOut[],
): string[] {
  const commands = all.filter(({ why }) => why === "tool_command");
  const hidden = all.filter(({ why }) => why === "hidden");
  const words: string[] = [];
  if (commands.length > 0)
    words.push(
      `${nameOf(tool)} treats ${and.format(commands.map(characterOf))} as ${commands.length === 1 ? "a command" : "commands"}. Goober sends ${it(commands.length)} written out, so ${commands.length === 1 ? "it stays" : "they stay"} plain text.`,
    );
  if (hidden.length > 0)
    words.push(
      `There ${hidden.length === 1 ? "is a character" : "are characters"} in this text that nobody can see. Goober sends ${it(hidden.length)} written out, as ${and.format(hidden.map(({ shown }) => shown))}.`,
    );
  return words;
}

// After the start --------------------------------------------------------------------------

export const handedOff = (tool: string): string =>
  `Handed off to ${nameOf(tool)}`;

export const startedAt = (run: CodingRun, now: number): string =>
  `Started ${momentOf(run.created_at, now)}.`;

export const AFTER = {
  lead: "This is what it was started with, word for word.",
  /** For one that was open already. */
  leadSent: "This is what it got, word for word.",
  text: "What it was asked for",
  works: "It runs in a tab of its own.",
  ended: "Its program has ended since.",
  /** After why there is none. */
  noTab: 'What was started is under "+", with what runs elsewhere.',
} as const;

// A text that an agent writes --------------------------------------------------------------

const wholeOf = (isThread: boolean): string =>
  `the whole ${isThread ? "thread" : "conversation"}`;

export const DRAFT = {
  // The button, and beside it what that costs and who pays.
  write: (name: string, isBackground: boolean) =>
    `Ask ${name} to write ${isBackground ? "the background" : "this"}`,
  again: (name: string) => `Ask ${name} to write it again`,
  /** Nothing came of it the last time. */
  retry: (name: string) => `Ask ${name} once more`,
  others: "Ask another agent",
  /** What whoever is asked has to go by. */
  from: (isThread: boolean) => `From ${wholeOf(isThread)}`,
  onPlan: (plan: string) => `on ${plan}`,
  upTo: "up to",
  free: "free",
  unknown: "cost unknown",
  onCredits: "on usage credits. Cost unknown",
  /** Nobody can say yes to them here, so there is no button. */
  asksFirst: (name: string, isThread: boolean) =>
    `${name} can write this from ${wholeOf(isThread)}, but your plan is used up. Send ${name} a message there to use your usage credits, which cost money.`,
  cannot: (names: readonly string[]) =>
    `${and.format(names)} can't write it, because there is no way to ${names.length === 1 ? "its model" : "their models"} yet.`,
  moreWasSaid: "More was said since.",

  // While it is written.
  isWriting: (name: string, isThread: boolean) =>
    `${name} is writing it from ${wholeOf(isThread)}`,
  elsewhere: (name: string, isThread: boolean) =>
    `${name} is writing a text from ${wholeOf(isThread)}, but not for this page.`,
  goOn: "You can leave this page.",
  stop: "Stop",
  stopping: "Stopping",
  showMine: "Show the text that is there",
  hideMine: "Hide it again",
  waits: (name: string) =>
    `${name} is writing the text. You see all of it before anything starts.`,

  // When it is there.
  wrote: (name: string, messages: number, thread: string | undefined) =>
    `${name} wrote this from ${messages.toLocaleString("en")} ${messages === 1 ? "message" : "messages"}${thread === undefined ? "" : ` in ${thread}`}.`,
  leftOut: (of: number) =>
    of === 1
      ? "A message with something that was looked up is not in it."
      : `${of.toLocaleString("en")} messages with something that was looked up are not in it.`,
  isLate: (name: string) =>
    `${name} has written it. This text has changed since you asked, so it is still here.`,
  keep: "Keep this one",

  // The way to what isn't on the page.
  takeMine: "Use my text again",
  takeMessage: "Use the message again",
  takeTheirs: (name: string) => `Use the text from ${name}`,
  takeNone: "Go on without a text",

  // An end without one.
  stopped: (name: string) => `${name} was stopped, so there is no text.`,
  tooLong: (name: string) =>
    `${name} wrote more than one reply can hold, so there is no whole text. Ask ${name} in the conversation what counts, and try again.`,
  declined: (name: string) => `${name} declined to write it.`,
  empty: (name: string) => `${name} wrote nothing.`,
  onlyTasks: (name: string) =>
    `${name} wrote only a list of tasks, and that has a place of its own in the plan.`,
  onlyQuestion: (name: string) =>
    `${name} had a question for you, and wrote no text. Answer it in the conversation, and try again.`,
  failed: (name: string) => `${name} couldn't write it.`,
  closed: (name: string) =>
    `The window was closed while ${name} was writing, so there is no text.`,
  lost: (name: string) =>
    `The connection to Goober's engine was lost while ${name} was writing, so there is no text.`,

  /** Nobody heard what it was. The engine has counted it. */
  isCounted: "What it cost counts toward today.",

  // The ways on from there.
  toConversation: "Open the conversation",
  limits: "Open limits",
  chooseLimits: "Choose limits",
  addKey: "Add a key",
  keys: "Models and keys",
  model: "Choose another model",
  price: "Enter the price",
  litellm: "Open LiteLLM",

  // When the page isn't on the screen.
  isThere: (name: string) =>
    `${name} has written the text for your coding tool.`,
  isWithout: (name: string) => `${name} wrote no text for your coding tool.`,
  dropped: (name: string, cost: string) =>
    `${name} stopped writing, because the build has started with the text that was there. ${cost}`,
  show: "Show it",
  why: "See why",
} as const;

// A tool that is open already --------------------------------------------------------------

/** Such as "today at 2:46 PM". */
type When = string;

export const OPEN = {
  /** The first thing to do. It ends in the name of the tool. */
  send: (tool: string) => `Send to ${nameOf(tool)}`,
  sendLater: "Send when it's done",
  /** Beside it, for a second one in the same folder. */
  another: "Start another one",
  early: "That was too soon to count, so nothing was sent. Press it again.",

  // How it stands with that one.
  idle: (tool: string) =>
    `${nameOf(tool)} is open in this folder and has nothing to do.`,
  interrupted: (tool: string) =>
    `${nameOf(tool)} is open in this folder and was interrupted.`,
  asks: (tool: string) => `${nameOf(tool)} is asking you something.`,
  errored: (tool: string) =>
    `${nameOf(tool)} is open in this folder and was stopped by an error.`,
  byHand: (tool: string) => `${nameOf(tool)} is open in this folder.`,

  // What comes of a click.
  goesOn: "It may have been in the middle of something. It goes on with this.",
  typed: "Anything you have typed in its terminal and not sent is lost.",
  whenDone: "This goes to it when it's done.",
  whenAllDone:
    "Something that it started still runs. This goes to it when that has ended.",
  answer: "Answer it first. Then you can hand this off.",
  look: "Look at what happened there first.",
  cannot:
    "Goober can't give it anything while it is open. End it in its tab, then hand off here.",
  unknown:
    "Goober isn't certain which conversation it is in, so it can't give it anything. End it in its tab, then hand off here.",
  /** `title` is what its tab says. */
  oneOf: (title: string | undefined, started: When) =>
    `Several are open. This goes to ${title ?? `the one that was started ${started}`}.`,
} as const;

/** After a click that was to send it, or right before that. */
export const NOT_SENT = {
  nothing: "Nothing was sent.",
  lost: "The connection to Goober's engine was lost, and nothing was sent because of that click.",
  finding:
    "The connection to Goober's engine was lost right after your click. Goober is finding out whether it was sent.",
  sending: (tool: string) => `Sending it to ${nameOf(tool)}.`,
  /** What has changed about the one that was shown. */
  gone: (tool: string) => `${nameOf(tool)} isn't open in this folder any more.`,
  asks: (tool: string) => `${nameOf(tool)} is asking you something now.`,
  errored: (tool: string) => `${nameOf(tool)} was stopped by an error.`,
  elsewhere: (tool: string) =>
    `${nameOf(tool)} is in another conversation now.`,
} as const;

/** Decisions that came right before the click. */
export const notIn = (questions: readonly string[]): string =>
  `${and.format(questions.map((each) => `"${each}"`))} came up just before you sent this, and isn't in it.`;

/** What was handed off, in a sentence about where it is. */
export const HANDED_OFF = "What you handed off";

export const WAITING = {
  title: (tool: string) => `Waits for ${nameOf(tool)}`,
  lead: "This is what it gets, word for word.",
  /** The user saw that text, and any other nobody has read. */
  planChanged:
    "Something in the plan has changed since. It gets the text as it is here.",
  /** The user has come here with another message meanwhile. */
  next: "The message you picked since then comes after this one.",
  back: "Take it back",
  now: "Send it now",
  /** At the top of the plan. */
  see: "See it",

  // It is here again, and nobody has got it.
  returned: "It wasn't sent.",
  /** At the top of the plan, where nothing else says what. */
  returnedHere: "What you handed off wasn't sent.",
  why: (tool: string, reason: ReviewReason | null) =>
    reason === "conversation_changed"
      ? `${nameOf(tool)} is in another conversation by now, so it didn't get this.`
      : reason === "content_purged"
        ? "Something in it was deleted for good while it waited."
        : reason === "engine_restarted"
          ? "Goober was restarted while it waited."
          : `${nameOf(tool)} didn't take it.`,
  lookAgain: "Look at it again",
  dismiss: "Dismiss",
} as const;

/** When it got one that was sent while it was open. */
export const sentAt = (at: number, now: number): string =>
  `Sent ${momentOf(at, now)}.`;

/** What an agent put at the end of its text that is not on the page. */
export function takenOff(
  what: DraftTakenOff,
  name: string,
  hasTasks: boolean,
): string {
  if (what === "question")
    return `${name} also asked you something. It isn't in this text, so look at it before you start: a coding tool can't ask ${name}.`;
  return `${name} also wrote a list of tasks. It isn't in this text${hasTasks ? ", because your tasks go along by themselves" : ""}.`;
}

/** What it cost, as a sentence. Null when nothing was charged. */
export function costOf(cost: Cost | null): string {
  if (cost === null) return "It cost nothing.";
  const { basis, micro_usd } = cost;
  if (basis === "plan") return "Your plan paid for it.";
  if (basis === "plan_or_credits")
    return "Your plan or your usage credits paid for it.";
  if (micro_usd === null) return "Goober can't see what it cost.";
  return basis === "measured"
    ? `It cost ${spentDollars(micro_usd)}.`
    : `It cost ${roundDollars(micro_usd)} at most.`;
}
