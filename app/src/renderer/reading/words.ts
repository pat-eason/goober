// What the app says about agents that read the files of a project. The same
// sentences are in the question, in the form for a new project and in its settings,
// so nobody can say yes to something else than what is in the settings later.

import type {
  AgentFiles,
  FileRead,
  LinesRead,
  ReadingPlace,
  ReplyReading,
} from "@goober/protocol";
import { nameWithPlace, short } from "../providers/data.ts";
import { BEHIND, COMPANIES, isPlan, LITELLM } from "../settings/providers.ts";
import { counted } from "../workspaces/words.ts";

const list = new Intl.ListFormat("en");

export const LET_READ = "Let agents read this project's files";
export const ASK_READ = `${LET_READ}?`;

/** A company, or the user's proxy, which is none and passes it on. */
function placeWords({ provider, address }: ReadingPlace): string {
  if (isPlan(provider)) return COMPANIES[BEHIND[provider]];
  const name = nameWithPlace(provider, address ? short(address) : undefined);
  return provider === LITELLM ? `${name}, which passes it on` : name;
}

/** Whoever gets what is read, for the end of a sentence. */
export function whoGetsIt(places: readonly ReadingPlace[]): string {
  // What comes after a comma of its own goes last.
  const [companies = [], proxies = []] = [false, true].map((isProxy) => [
    ...new Set(
      places
        .filter(({ provider }) => (provider === LITELLM) === isProxy)
        .map(placeWords),
    ),
  ]);
  const all = [...companies, ...proxies];
  return all.length === 0 ? "each agent's provider" : list.format(all);
}

/** What a yes means. */
export const whatItMeans = (places: readonly ReadingPlace[]): string =>
  `They can't change anything. What they read is sent to ${whoGetsIt(places)}. Goober leaves out files that git ignores and hides most secrets, but it can't find every one.`;

/** Who is there just now, each with who gets it. Also true while nobody may read. */
export const whoReads = (
  agents: readonly { name: string; place: ReadingPlace }[],
): string =>
  `Agents here now: ${list.format(agents.map(({ name, place }) => `${name} (${placeWords(place)})`))}.`;

/** One that is called after the work is a sentence, which isn't to run into this one. */
const inQuotes = (name: string): string =>
  /\s/.test(name) ? `"${name}"` : name;

/** The names of projects, but no more of them than somebody reads. */
const some = (projects: readonly string[]): string =>
  list.format([
    ...projects.slice(0, 2).map(inQuotes),
    ...(projects.length > 2 ? [`${projects.length - 2} more`] : []),
  ]);

/**
 * Somebody comes into projects whose files agents may read, with a provider that had
 * nothing of them. The user said yes before that, so this is said wherever it happens,
 * and only in these words.
 */
export const canAlsoRead = (
  names: readonly string[],
  projects: readonly string[],
  place: ReadingPlace,
): string =>
  `${list.format(names)} can also read the files of ${some(projects)}. What ${names.length === 1 ? "it reads" : "they read"} goes to ${placeWords(place)}.`;

export const ANSWERED = {
  // The user can be in another project before it is gone.
  yes: (project: string) => `Agents can read the files of ${project} now.`,
  no: (project: string) => `Agents don't read the files of ${project}.`,
  where: "Project settings",
} as const;

/** Of an agent whose model took no tools. */
export const cantRead = (name: string): string =>
  `${name} can't read files. Its model refused when it was offered to look something up, so it only knows what is said to it.`;
/** Of one whose company has none for this model, the way Goober asks it. */
export const noWay = (name: string): string =>
  `${name} can't read files. Its provider doesn't offer that for this model.`;

/** The user has changed the model behind that name, or thinks it was a mistake. */
export const AGENT_CAN_TRY = (name: string): string =>
  `${name} is offered files again with its next reply.`;

export const whyNot = (name: string, { why_not }: AgentFiles): string =>
  why_not === "refused" ? cantRead(name) : noWay(name);

/** "Read 3 files", and what else there is to say about looking around. */
export function readWords({ rounds, files, folders }: ReplyReading): string {
  const all = [
    files > 0 && counted(files, "file", "files"),
    folders > 0 && counted(folders, "folder", "folders"),
  ].filter((each) => each !== false);
  if (all.length > 0) return `Read ${all.join(" and ")}`;
  return rounds > 0 ? "Looked in the project and found nothing" : "";
}

/** "lines 1 to 40 and 80", or nothing for all of a folder. */
export function linesWords(lines: readonly LinesRead[]): string {
  if (lines.length === 0) return "";
  const all = lines.map(({ from, to }) =>
    from === to ? `${from}` : `${from} to ${to}`,
  );
  const isOne = lines.length === 1 && lines[0]?.from === lines[0]?.to;
  return `${isOne ? "line" : "lines"} ${list.format(all)}`;
}

/** What it is called is on the screen already, and is the same for all of it. */
export const TOP_FOLDER = "The project's top folder";

/** Where it is. Which folder of the project it is in only if there are several. */
export function pathWords(
  { repository, path, is_folder }: FileRead,
  isOneOfMany: boolean,
): string {
  const within = is_folder && path !== "" ? `${path}/` : path;
  return isOneOfMany ? `${repository}/${within}` : within;
}

/** Beside what an agent has written after it or another one has read files. */
export const AFTER_READING = "Written after reading files.";
export const WHY_THAT_MATTERS =
  "It can repeat what somebody has put into one of them.";
/** Under a decision, where the number keys would be. */
export const CLICK_ONLY =
  "The number keys are off here, because this was written after files were read.";
/** In the question before a link opens. */
export const LINK_AFTER_READING =
  "This was written after files were read, so Goober always asks. The site learns everything that is in this address, and a file can tell an agent to put something of yours into it.";
