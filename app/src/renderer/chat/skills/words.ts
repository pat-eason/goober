// What the app says about skills. docs/SKILLS.md says the same with more words.

import { SKILL_LIMITS, type SkillEntry, type SkillRef } from "@goober/protocol";
import { plainName } from "../../identifiers/names.tsx";
import { counted } from "../../workspaces/words.ts";

const MOST_KB = SKILL_LIMITS.bytes / 1024;

export const SKILLS = {
  /** The list, for a screen reader. */
  list: "Skills and commands",
  open: "Use a skill or a command",
  skills: "Skills",
  /** What the user can also do with a button on this screen. */
  commands: "Goober",
  tooLong: `Too long to use. ${MOST_KB} KB is the most.`,
  looking: "Looking for skills\u{2026}",
  /** Sent before anybody knows what its first word is. */
  waits:
    "Goober is still looking for this skill. Nothing is sent until you can see here what goes along.",
  /** After what goes along, when it wasn't there yet as the user sent it. */
  again: "Press Return again to send it.",
  copy: "Copy these instructions",
} as const;

const WHOSE = {
  list: { project: "This project", user: "Your Mac" },
  sentence: { project: "this project", user: "your Mac" },
} as const;

const FOLDERS: Readonly<Record<SkillRef["place"], string>> = {
  claude_skills: ".claude/skills",
  claude_commands: ".claude/commands",
  agents_skills: ".agents/skills",
  codex_skills: ".codex/skills",
  codex_prompts: ".codex/prompts",
};

/** `folder` is there when the project has several. */
export const whoseIs = (
  { folder_id }: SkillRef,
  folder: SkillEntry["folder"],
  where: keyof typeof WHOSE,
): string =>
  folder_id === null
    ? WHOSE[where].user
    : folder
      ? plainName(folder)
      : WHOSE[where].project;

/**
 * Where a skill is from, among all that there are. Two with one name that are in the
 * same project are told apart by their folders.
 */
export function whereFrom(
  { skill, folder }: SkillEntry,
  all: readonly SkillEntry[],
  where: keyof typeof WHOSE,
): string {
  const whose = whoseIs(skill, folder, where);
  const alike = all.filter(
    ({ skill: { name, folder_id } }) =>
      name === skill.name && folder_id === skill.folder_id,
  );
  return alike.length > 1 ? `${whose}, ${FOLDERS[skill.place]}` : whose;
}

/** Below the list, when somebody could miss one. */
export function whatIsMissing(
  leftOut: number,
  isMore: boolean,
): string | undefined {
  const all = [
    isMore &&
      `Goober looks at ${SKILL_LIMITS.listed} skills at most, and there are more.`,
    leftOut > 0 &&
      `${counted(leftOut, "skill", "skills")} can't be used here. The name has a space or a hidden character in it, or a link leads to where Goober doesn't look.`,
  ].filter((each) => each !== false);
  return all.length === 0 ? undefined : all.join(" ");
}

/** Nothing was found, and this is where one would be. */
export const NO_SKILLS = `No skills yet. Goober finds those in ${FOLDERS.claude_skills}, ${FOLDERS.claude_commands}, ${FOLDERS.agents_skills} and ${FOLDERS.codex_skills}, in this project and in your home folder.`;

export const cantLook = (why: string): string =>
  `Goober couldn't look for skills. ${why}`;

/**
 * Before it is sent. `from` is there when it is the project's, which somebody else may
 * have written, and when several have this name. `size` is "6 KB", and `to` is everybody
 * who gets it.
 */
export const goesAlong = (
  name: string,
  from: string | undefined,
  size: string,
  to: string | undefined,
): string =>
  `${name}${from === undefined ? "" : ` from ${from}`}: ${size} of instructions go ${to === undefined ? "" : `to ${to} `}with this message.`;

export const isTooLong = (name: string): string =>
  `${name} is too long to send. A skill can have ${MOST_KB} KB at most.`;

/** The user chose it from the list. Another one with this name may be there. */
export const isGone = (name: string): string =>
  `The ${name} that you chose isn't there any more. Type / to choose again.`;

/** Nobody could look, so nobody knows whether there is a skill with this name. */
export const goesWithout = (name: string): string =>
  `Goober couldn't look for skills. If you send this now, /${name} is only text.`;

/** What the field behind the name is for, for whoever can't see it there. */
export const wants = (hint: string): string => `After its name: ${hint}`;

/** On the name of a skill in a message that was sent. */
export const showWhatTheyGot = "Show what the agents got";

/** Above that. */
export const whatTheyGot = (whose: string, size: string): string =>
  `This went to the agents with your message: ${size} from ${whose}, as it was then. Goober runs nothing that is in it.`;
