// A skill that goes along with the message in the field: which one it is, what is said
// about it before anything is sent, and what the user can write after its name.

import type { SkillEntry } from "@goober/protocol";
import { useEffect } from "react";
import { useSetting } from "../../nav/data/workspace.ts";
import { whoGetsIt } from "../../reading/words.ts";
import { announce } from "../../settings/parts/messages.ts";
import { sizeOf } from "../../workarea/plan/documents/words.ts";
import type { Participant } from "../composer.tsx";
import type { Line } from "../data/conversation.ts";
import {
  afterName,
  isLong,
  look,
  nameIn,
  type Skills,
  skillFor,
  useSkills,
} from "./data.ts";
import {
  goesAlong,
  goesWithout,
  isTooLong,
  SKILLS,
  wants,
  whereFrom,
} from "./words.ts";

export interface Going {
  known: Skills;
  /** Undefined while the text names none. */
  entry: SkillEntry | undefined;
}

/**
 * `own` is what the user has written. The engine is asked once they are in the field
 * and that begins with a slash, and not for a draft that nobody has gone back to.
 */
export function useGoing(
  line: Line,
  own: string,
  project: string | undefined,
  isHere: boolean,
): Going {
  const known = useSkills(project);
  const isWanted = isHere && own.trimStart().startsWith("/");
  useEffect(() => {
    if (isWanted) void look(project);
  }, [isWanted, project]);
  return { known, entry: skillFor(line, own, known.skills ?? []) };
}

/** Said before it is sent. Nothing for a text that is only text. */
export function GoingLine({
  own,
  going: { known, entry },
  due,
  isWaiting,
}: {
  own: string;
  going: Going;
  /** Who gets the message. */
  due: readonly Participant[];
  /** The user has sent it, and nobody knows yet what its first word is. */
  isWaiting: boolean;
}) {
  const address = useSetting("litellm.address") ?? null;
  const name = nameIn(own);
  const said = () => {
    if (name === undefined) return undefined;
    if (isWaiting) return SKILLS.waits;
    if (entry === undefined)
      return known.problem === undefined ? undefined : goesWithout(name);
    if (isLong(entry)) return isTooLong(name);
    const all = known.skills ?? [];
    const isOne = all.filter(({ skill }) => skill.name === name).length === 1;
    return goesAlong(
      name,
      isOne ? undefined : whereFrom(entry, all, "sentence"),
      sizeOf(entry.bytes),
      due.length === 0
        ? undefined
        : whoGetsIt(
            due.map(({ agent: { provider } }) => ({ provider, address })),
          ),
    );
  };
  const words = said();
  const heard = entry?.hint ? `${words} ${wants(entry.hint)}` : words;
  const isSaid = words !== undefined;
  useEffect(() => {
    if (isSaid && heard !== undefined) announce(heard);
  }, [isSaid, heard]);
  return isSaid && <p className="note going">{words}</p>;
}

/** In the field, behind the name, until something is written there. */
export function HintBehind({
  text,
  own,
  entry,
}: {
  text: string;
  own: string;
  entry: SkillEntry | undefined;
}) {
  if (!entry?.hint || afterName(own).trim() !== "") return null;
  return (
    <div className="going-hint" aria-hidden="true" dir="auto">
      <span className="going-text">{text}</span>
      {/\s$/.test(text) ? "" : " "}
      {entry.hint}
    </div>
  );
}
