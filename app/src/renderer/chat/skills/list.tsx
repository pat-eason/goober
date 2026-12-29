// What comes with a `/` at the beginning of a message: the skills that can go along
// with it, and what else the user can do right here. The skills come first. Choosing
// one only writes its name, so whoever presses Return too early has done nothing yet.

import type { Project, SkillEntry, SkillRef } from "@goober/protocol";
import { useEffect, useState } from "react";
import { explainCode } from "../../nav/data/problems.ts";
import { Icon } from "../../shell/icons.tsx";
import { filesMissing } from "../../workspaces/folder-line.tsx";
import type { Offer, Option } from "../options.tsx";
import type { Command } from "./commands.tsx";
import { isLong, type Skills, type Slash } from "./data.ts";
import {
  cantLook,
  NO_SKILLS,
  SKILLS,
  whatIsMissing,
  whereFrom,
} from "./words.ts";

/**
 * How well a name fits what is written: 0 for the name itself, 1 for its beginning, 2
 * for that of a word in it, and undefined if it doesn't.
 */
export function fitOf(name: string, part: string): number | undefined {
  const [all, wanted] = [name.toLowerCase(), part.toLowerCase()];
  if (all === wanted) return 0;
  const begins = [all, all.replaceAll(" ", "")];
  if (begins.some((name) => name.startsWith(wanted))) return 1;
  return all.split(/[\s\-_.:]+/).some((word) => word.startsWith(wanted))
    ? 2
    : undefined;
}

/** Those that fit, the best first, and otherwise in the order that they are in. */
export const fitting = <T,>(
  all: readonly T[],
  part: string,
  nameOf: (one: T) => string,
): { one: T; fit: number }[] =>
  all
    .flatMap((one) => {
      const fit = fitOf(nameOf(one), part);
      return fit === undefined ? [] : { one, fit };
    })
    .toSorted((a, b) => a.fit - b.fit);

const idOf = ({ folder_id, place, name }: SkillRef): string =>
  `skill ${folder_id ?? ""} ${place} ${name}`;

const idOfCommand = ({ id }: Command): string => `command ${id}`;

/** Until there is an answer nothing is shown, so that nothing jumps. */
const PATIENCE_MS = 250;

/** Whether something that is usually there at once takes longer than that. */
export function useIsLate(isWaiting: boolean): boolean {
  const [isLate, setLate] = useState(false);
  useEffect(() => {
    if (!isWaiting) return;
    const timer = setTimeout(() => setLate(true), PATIENCE_MS);
    return () => {
      clearTimeout(timer);
      setLate(false);
    };
  }, [isWaiting]);
  return isWaiting && isLate;
}

export function useSlash(
  slash: Slash | undefined,
  { skills, leftOut, isMore, isLooking, problem }: Skills,
  /** The one that the user chose isn't there any more, so there is a choice again. */
  isGone: boolean,
  commands: () => readonly Command[],
  project: Project | undefined,
  write: { skill: (skill: SkillRef) => void; command: (it: Command) => void },
): Offer | undefined {
  const isWaiting =
    slash !== undefined && skills === undefined && problem === undefined;
  const isLate = useIsLate(isWaiting);
  if (slash === undefined || (isWaiting && !isLate)) return undefined;
  const known = skills ?? [];
  // Behind the name of a skill the user has begun to write what it is about.
  const [word = "", ...more] = slash.part.split(" ");
  const isBegun = isGone || known.some(({ skill }) => skill.name === word);
  if (more.length > 0 && (isBegun || isWaiting)) return undefined;
  const fits = (part: string) =>
    fitting(known, part, ({ skill }) => skill.name);
  // When nothing is like the one that is gone, there is all the rest.
  const part = isGone && fits(word).length === 0 ? "" : slash.part;
  const some = fits(part);
  const others = fitting(commands(), part, ({ name }) => name);
  const [skill] = some;
  const [command] = others;
  const isAlone = some.length === 1 && others.length === 0;
  // It is written out, and there is nothing left to choose.
  if (isAlone && skill?.one.skill.name === part && !isGone) return undefined;
  const isBare = part === "";
  // It is text like any other, and nothing is said about it.
  if (!isBare && some.length + others.length === 0 && !isWaiting)
    return undefined;
  const missing = project && filesMissing(project.workspace.state);
  const help = [
    isWaiting && isLooking && SKILLS.looking,
    isBare && problem !== undefined && cantLook(explainCode(problem)),
    isBare && missing,
    isBare && skills?.length === 0 && missing === undefined && NO_SKILLS,
    isBare && whatIsMissing(leftOut, isMore),
  ].filter((each) => typeof each === "string");
  return {
    written: `/${slash.part}`,
    label: SKILLS.list,
    groups: [
      {
        label: SKILLS.skills,
        all: some.map(
          ({ one: entry }): Option => ({
            id: idOf(entry.skill),
            shown: <Skill entry={entry} all={known} />,
            choose: isLong(entry) ? undefined : () => write.skill(entry.skill),
          }),
        ),
      },
      {
        label: SKILLS.commands,
        all: others.map(({ one: it }) => ({
          id: idOfCommand(it),
          shown: <Does it={it} />,
          choose: () => write.command(it),
        })),
      },
    ],
    // `/plan` is the plan, and not a skill with that word in its name.
    best:
      command && (skill === undefined || command.fit < skill.fit)
        ? idOfCommand(command.one)
        : undefined,
    help: help.length === 0 ? undefined : help.join(" "),
  };
}

function Skill({
  entry,
  all,
}: {
  entry: SkillEntry;
  all: readonly SkillEntry[];
}) {
  const { skill, description } = entry;
  const about = isLong(entry) ? SKILLS.tooLong : description;
  return (
    <>
      <span className="mention-file">
        <SkillIcon />
      </span>
      <span className="name slash-name">{skill.name}</span>
      {/* The spaces are for whoever hears it in one piece. */}{" "}
      <span
        className="note slash-about"
        title={about ?? undefined}
        dir={about === null ? undefined : "auto"}
      >
        {about}
      </span>{" "}
      <span className="note slash-from">{whereFrom(entry, all, "list")}</span>
    </>
  );
}

const Does = ({ it: { name, icon, keys } }: { it: Command }) => (
  <>
    <span className="mention-file">{icon}</span>
    <span className="name">{name}</span>
    {keys !== undefined && (
      <span className="note slash-from" aria-hidden="true">
        {keys}
      </span>
    )}
  </>
);

/** A page with something on it that is to be done. */
export const SkillIcon = () => (
  <Icon>
    <path d="M4 2.500h8v11H4zM6.300 5.500h3.400M6.300 8h3.400M6.300 10.500h1.700" />
  </Icon>
);

export const SlashIcon = () => (
  <Icon>
    <path d="M10.300 3 5.700 13" />
  </Icon>
);
