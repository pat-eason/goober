// What is different from what the user was shown, by name: which decision, which
// task, which branch. The engine says what kind of thing it is, and the two
// previews say the rest.

import type {
  HandoffDecisions,
  HandoffPart,
  HandoffPreview,
  HandoffTask,
  TaskReview,
} from "@goober/protocol";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { numberOf } from "../tasks/words.ts";
import { nameOf } from "../tools/names.ts";
import { NOT_SENT } from "./words.ts";

interface Versioned {
  id: string;
  number: number;
  revision: number;
  /** As a sentence has it. */
  name: string;
  /** Everything else that a tool is told of it. */
  says: string;
}

/** So many are named. A page of names is no help. */
const NAMED = 3;

const quoted = (text: string): string => `"\u2068${marked(text)}\u2069"`;

const decisionsIn = (all: HandoffDecisions): Versioned[] => [
  ...all.decided.map(({ id, number, revision, question, answer }) => ({
    id,
    number,
    revision,
    name: quoted(question),
    says: answer,
  })),
  ...all.open.map(({ id, number, revision, question }) => ({
    id,
    number,
    revision,
    name: quoted(question),
    says: "",
  })),
];

const tasksIn = (all: readonly HandoffTask[]): Versioned[] =>
  all.map(({ task_id: id, number, revision, title }) => ({
    id,
    number,
    revision,
    name: `${numberOf(number)} ${title === "purged" ? plainName(title) : quoted(written(title))}`,
    says: "",
  }));

const several = (names: readonly string[]): string => {
  const some = names.slice(0, NAMED);
  const more = names.length - some.length;
  if (more > 0) some.push(`${more.toLocaleString("en")} more`);
  return some.length < 2
    ? (some[0] ?? "")
    : `${some.slice(0, -1).join(", ")} and ${some.at(-1)}`;
};

/** One sentence for what is new, one for what is gone, and one for the rest. */
function compare(
  what: readonly [one: string, many: string],
  before: readonly Versioned[],
  now: readonly Versioned[],
): string[] {
  const was = new Map(before.map((it) => [it.id, it]));
  const is = new Map(now.map((it) => [it.id, it]));
  const [one, many] = what;
  const words: string[] = [];
  const say = (all: readonly Versioned[], single: string, plural: string) => {
    if (all.length > 0)
      words.push(
        `The ${all.length === 1 ? one : many} ${several(all.map(({ name }) => name))} ${all.length === 1 ? single : plural}.`,
      );
  };
  say(
    now.filter(({ id, revision, says }) => {
      const it = was.get(id);
      return it && (it.revision !== revision || it.says !== says);
    }),
    "has changed",
    "have changed",
  );
  say(
    now.filter(({ id }) => !was.has(id)),
    "is new",
    "are new",
  );
  say(
    before.filter(({ id }) => !is.has(id)),
    "isn't part of this any more",
    "aren't part of this any more",
  );
  return words;
}

/** A line among the facts beside the text. */
export type Fact = "version" | "folder" | "branch" | "tasks";

/** Those that say something else than they did. */
export function factsChanged(
  before: HandoffPreview,
  now: HandoffPreview,
): ReadonlySet<Fact> {
  const left = (it: HandoffPreview) =>
    JSON.stringify(
      [it.tasks, it.tasks_left_out].map((some) =>
        some.map(({ task_id, revision }) => [task_id, revision]),
      ),
    );
  const all: [Fact, boolean][] = [
    ["version", before.tool.version !== now.tool.version],
    ["folder", before.folder.path !== now.folder.path],
    ["branch", before.folder.branch !== now.folder.branch],
    ["tasks", left(before) !== left(now)],
  ];
  return new Set(all.filter(([, isOther]) => isOther).map(([fact]) => fact));
}

/**
 * What is different in the open tasks since the user was shown them. Nothing when
 * they are the same.
 */
export function tasksBetween(before: TaskReview, now: TaskReview): string[] {
  const all = ({ tasks, left_out }: TaskReview) =>
    tasksIn(
      [...tasks.map(({ task }) => task), ...left_out].map((task) => ({
        ...task,
        task_id: task.id,
      })),
    );
  const words = compare(["task", "tasks"], all(before), all(now));
  if (words.length > 0) return words;
  // They are the same tasks and say the same. What is left is how they stand.
  const isOther = (of: (review: TaskReview) => unknown) =>
    JSON.stringify(of(before)) !== JSON.stringify(of(now));
  if (isOther(({ left_out }) => left_out.map(({ id }) => id).sort()))
    return ["Others of them are left out now."];
  if (isOther(({ tasks }) => tasks.map(({ task }) => task.id)))
    return ["They are in another order now."];
  if (isOther(({ tasks }) => tasks.map((each) => each.after_not_in_build)))
    return ["What some of them come after is different now."];
  return [];
}

const branchOf = ({ folder }: HandoffPreview): string | undefined =>
  folder.branch === null ? undefined : marked(folder.branch);

/**
 * Sentences about everything that is different in `now`. `parts` is what the
 * engine has found, which can be more than the previews show: it may have been
 * changed back, or it is something that a preview has no word for.
 */
export function changesBetween(
  before: HandoffPreview,
  now: HandoffPreview,
  parts: readonly HandoffPart[] = [],
): string[] {
  const words: string[] = [];
  if (
    before.tool.id === now.tool.id &&
    before.tool.version !== now.tool.version
  )
    words.push(
      `${nameOf(now.tool.id)} is version ${marked(now.tool.version)} now. It was ${marked(before.tool.version)}.`,
    );
  if (before.folder.path !== now.folder.path)
    words.push("The project works in another folder now.");
  const [was, is] = [branchOf(before), branchOf(now)];
  if (was !== is) {
    if (is === undefined)
      words.push(`No branch is checked out in the folder now. It was ${was}.`);
    else if (was === undefined)
      words.push(`The folder is on the branch ${is} now.`);
    else words.push(`The folder is on the branch ${is} now. It was on ${was}.`);
  }
  const decisions = compare(
    ["decision", "decisions"],
    decisionsIn(before.decisions),
    decisionsIn(now.decisions),
  );
  const tasks = compare(
    ["task", "tasks"],
    tasksIn(before.tasks),
    tasksIn(now.tasks),
  );
  const left = compare(
    ["open task", "open tasks"],
    tasksIn(before.tasks_left_out),
    tasksIn(now.tasks_left_out),
  );
  words.push(...documentBetween(before, now), ...decisions, ...tasks, ...left);
  if (parts.includes("deleted"))
    words.push(
      "Something in this conversation was deleted. Check that your text doesn't repeat it.",
    );
  if (parts.includes("open")) words.push(openBetween(before, now));
  if (words.length > 0) return words;
  const kinds = parts.flatMap((part) => NAMES[part] ?? []);
  if (kinds.length > 0)
    return [`It was ${several(kinds)}. By now it is as you saw it again.`];
  return before.text === now.text
    ? []
    : ["The text isn't the same as before. This is how it is now."];
}

/** Of the same one. Another one is what the user has chosen, and no news to them. */
function documentBetween(
  { document: before }: HandoffPreview,
  { document: now }: HandoffPreview,
): string[] {
  const [was, is] = [before?.document, now?.document];
  return was && is && was.id === is.id && was.version !== is.version
    ? [
        `The plan document has changed. It is version ${is.version} now, and it was version ${was.version}.`,
      ]
    : [];
}

/** Why the tool that was shown as open got nothing. */
function openBetween(
  { open: before, tool }: HandoffPreview,
  { open: now }: HandoffPreview,
): string {
  const name = before?.run.tool ?? tool.id;
  if (now === null || now.run.id !== before?.run.id) return NOT_SENT.gone(name);
  if (now.reason === "needs_you") return NOT_SENT.asks(name);
  if (now.reason === "errored") return NOT_SENT.errored(name);
  return NOT_SENT.elsewhere(name);
}

const NAMES: Partial<Record<HandoffPart, string>> = {
  document: "the plan document",
  tasks: "the tasks",
  decisions: "a decision",
  thread: "the thread that this came from",
  tool: "the coding tool",
  folder: "the folder",
  branch: "the branch",
};
