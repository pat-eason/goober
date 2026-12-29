// The skills that a message can begin with. The engine knows where they are and reads
// them, and the page says a name and whose it is, never a path.
//
// It is asked only when somebody writes a slash at the beginning of a message, or has
// one there and goes on. What it said stays in memory until the next time.

import {
  SKILL_LIMITS,
  type SkillEntry,
  type SkillRef,
  type SkillSize,
} from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { call, EngineError } from "../../shell/engine.ts";
import { keyOf, type Line } from "../data/conversation.ts";

/** What a name is made of, as in the engine. `web:page` is one in a folder. */
const NAME = String.raw`[\p{Alphabetic}\p{N}_.:\-]`;
const BEGUN = new RegExp(String.raw`^(\s*)/(${NAME}*)(?=\s|$)`, "u");

/** A few words in one line. */
const WORDS = /^\/\S+(?: \S*){1,4}$/;

/** Where the word behind a slash is, and as much of it as is before the caret. */
export interface Slash {
  from: number;
  to: number;
  /** With a space in it, it is what the user can do here, or only a text. */
  part: string;
}

/**
 * What the user has written, without what the app has put before it, such as whom a
 * thread is about. The user begins after that.
 */
export const ownPart = (text: string, begun: string): string =>
  text.startsWith(begun) ? text.slice(begun.length) : text;

/**
 * The slash that a text begins with, while the caret is in its word. One further on
 * is part of a sentence or of a path, and so is `/usr/local` at the beginning.
 */
export function slashAt(
  text: string,
  caret: number,
  begun = "",
): Slash | undefined {
  const own = ownPart(text, begun);
  const skipped = text.length - own.length;
  const [all, blank] = BEGUN.exec(own) ?? [];
  if (all === undefined || blank === undefined) return undefined;
  const [from, end] = [skipped + blank.length, skipped + all.length];
  // What the user can do here often has several words, as "Start a thread" does.
  const isGoingOn = caret === text.length && WORDS.test(text.slice(from));
  const to = isGoingOn ? caret : end;
  if (caret <= from || caret > to) return undefined;
  return { from, to, part: text.slice(from + 1, caret) };
}

/**
 * How a message with a skill is sent. The engine wants the name at the very beginning,
 * and what the app has put there comes last, so that it isn't the first thing that the
 * skill is given.
 */
export function nameFirst(text: string, begun: string): string {
  const own = ownPart(text, begun);
  if (own === text) return text;
  const between = own.trimEnd().includes("\n") ? "\n\n" : " ";
  return `${own.trim()}${between}${begun.trim()}`;
}

/** The name behind that slash. Whether there is such a skill is another question. */
export const nameIn = (text: string): string | undefined =>
  BEGUN.exec(text)?.[2] || undefined;

/** What the user wrote after it. */
export const afterName = (text: string): string =>
  text.slice(BEGUN.exec(text)?.[0].length ?? 0);

export const isSame = (a: SkillRef, b: SkillRef): boolean =>
  a.name === b.name && a.place === b.place && a.folder_id === b.folder_id;

// Which one, where several have the same name --------------------------------------

/** What was chosen from the list, by the field. It is in no file. */
const chosen = new Map<string, SkillRef>();

/** Until something else is chosen there, or the text begins with another name. */
export const choose = (line: Line, skill: SkillRef): void =>
  void chosen.set(keyOf(line), skill);

/** The text begins with this name now, or with none. A choice of another is over. */
export function nameIs(line: Line, name: string | undefined): void {
  if (chosen.get(keyOf(line))?.name !== name) chosen.delete(keyOf(line));
}

/**
 * The skill that goes along with this text. Whoever wrote the name by hand means the
 * first one that has it, which is the one of the project. One that the user chose is
 * `gone` when it isn't there any more, and no other takes its place: one with the same
 * name can be from somebody else. `skills` is undefined until anybody has said.
 */
export function skillFor(
  line: Line,
  text: string,
  skills: readonly SkillEntry[] | undefined,
): SkillEntry | "gone" | undefined {
  const name = nameIn(text);
  if (name === undefined || skills === undefined) return undefined;
  const known = chosen.get(keyOf(line));
  if (known?.name === name)
    return skills.find(({ skill }) => isSame(skill, known)) ?? "gone";
  return skills.find(({ skill }) => skill.name === name);
}

/** Longer than what the engine sends. */
export const isLong = ({ bytes }: SkillEntry): boolean =>
  bytes > SKILL_LIMITS.bytes;

// How much goes along --------------------------------------------------------------

/** What the engine said about a skill and one text. */
export interface Measured {
  skill: SkillRef;
  text: string;
  /** Undefined when it can't be sent. */
  size: SkillSize | undefined;
  /** Why not, by its code. */
  problem: string | undefined;
}

/** How long the text of a skill is that would go along with this message. */
export const measure = (
  project: string | undefined,
  text: string,
  skill: SkillRef,
): Promise<Measured> =>
  call("skill.measure", {
    text,
    skill,
    ...(project !== undefined && { project_id: project }),
  }).then(
    (size) => ({ skill, text, size, problem: undefined }),
    (error) => ({ skill, text, size: undefined, problem: codeOf(error) }),
  );

const codeOf = (error: unknown): string =>
  error instanceof EngineError ? error.code : "internal";

// The list -------------------------------------------------------------------------

export interface Skills {
  /** Undefined as long as nobody has ever said. */
  skills: readonly SkillEntry[] | undefined;
  leftOut: number;
  isMore: boolean;
  isLooking: boolean;
  /** Why there is no newer answer, by its code. */
  problem: string | undefined;
}

const NOTHING: Skills = {
  skills: undefined,
  leftOut: 0,
  isMore: false,
  isLooking: false,
  problem: undefined,
};

const known = new Map<string, Skills>();
const looking = new Map<string, Promise<Skills>>();
const listeners = new Set<() => void>();

const watch = (changed: () => void): (() => void) => {
  listeners.add(changed);
  return () => listeners.delete(changed);
};

/** Of a project and the user's own. Without a project, those alone. */
export const skillsOf = (project: string | undefined): Skills =>
  known.get(project ?? "") ?? NOTHING;

export const useSkills = (project: string | undefined): Skills =>
  useSyncExternalStore(watch, () => skillsOf(project));

function put(project: string | undefined, change: Partial<Skills>): Skills {
  const now = { ...skillsOf(project), ...change };
  known.set(project ?? "", now);
  for (const listener of [...listeners]) listener();
  return now;
}

/** Ask what there is now. Two who ask at the same time get the same answer. */
export function look(project: string | undefined): Promise<Skills> {
  const key = project ?? "";
  const running = looking.get(key);
  if (running) return running;
  put(project, { isLooking: true });
  const done = call(
    "skill.list",
    project === undefined ? {} : { project_id: project },
  )
    .then(
      ({ skills, left_out, truncated }): Partial<Skills> => ({
        skills,
        leftOut: left_out,
        isMore: truncated,
        problem: undefined,
      }),
      (error): Partial<Skills> => ({ problem: codeOf(error) }),
    )
    .then((change) => {
      looking.delete(key);
      return put(project, { ...change, isLooking: false });
    });
  looking.set(key, done);
  return done;
}
