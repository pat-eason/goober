// A skill that goes along with the message in the field: which one it is, what is said
// about it before anything is sent, and what the user can write after its name.
//
// A repository can bring skills of its own, and somebody else may have written them. So
// nothing goes along that this line hasn't named, with where it is from and how much of
// it there is.

import type { SkillEntry } from "@goober/protocol";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { explainCode } from "../../nav/data/problems.ts";
import { useSetting } from "../../nav/data/workspace.ts";
import { whoGetsIt } from "../../reading/words.ts";
import { announce } from "../../settings/parts/messages.ts";
import { sizeOf } from "../../workarea/plan/documents/words.ts";
import type { Participant } from "../composer.tsx";
import type { Line } from "../data/conversation.ts";
import {
  afterName,
  isLong,
  isSame,
  look,
  type Measured,
  measure,
  nameFirst,
  nameIn,
  ownPart,
  type Skills,
  skillFor,
  useSkills,
} from "./data.ts";
import { useIsLate } from "./list.tsx";
import {
  goesAlong,
  goesWithout,
  isTooLong,
  SKILLS,
  wants,
  whereFrom,
} from "./words.ts";

/** What becomes of the first word when the message is sent. */
export type Fate =
  /** There is no skill with this name, or there is no name. */
  | { is: "text" }
  /** Nobody could look, so it would be only text. */
  | { is: "unsure" }
  | { is: "gone" }
  | { is: "long" }
  /** The engine wouldn't send it, for this reason. */
  | { is: "refused"; code: string }
  /** Nobody has said yet what it is, or how much. */
  | { is: "open" }
  | { is: "goes"; entry: SkillEntry; size: string };

export function fateOf(
  name: string | undefined,
  { skills, problem }: Pick<Skills, "skills" | "problem">,
  meant: SkillEntry | "gone" | undefined,
  measured: Measured | undefined,
): Fate {
  if (name === undefined) return { is: "text" };
  if (meant === "gone") return { is: "gone" };
  if (meant === undefined) {
    if (problem !== undefined) return { is: "unsure" };
    return { is: skills === undefined ? "open" : "text" };
  }
  if (isLong(meant)) return { is: "long" };
  if (!measured || !isSame(measured.skill, meant.skill)) return { is: "open" };
  const { size, problem: code } = measured;
  return size === undefined
    ? { is: "refused", code: code ?? "internal" }
    : { is: "goes", entry: meant, size: sizeOf(size.bytes) };
}

/** The same for two about which the user is told the same. */
export const namedBy = (fate: Fate): string =>
  JSON.stringify(
    fate.is === "goes" ? [fate.entry.skill, fate.size] : Object.values(fate),
  );

export interface Going {
  known: Skills;
  fate: Fate;
  /** What the line names, to tell whether that has changed. */
  named: string;
  /** Undefined while the text names none. */
  entry: SkillEntry | undefined;
  /** Everything that was asked about what is in the field has an answer. */
  isSettled: boolean;
  /** And there is nothing to ask again before it is sent. */
  isSure: boolean;
  /** Ask again, unless somebody is asking already. */
  retry: () => void;
}

/** While somebody writes, the engine is asked when they pause. */
const PAUSE_MS = 200;

/** What the engine says of a skill that isn't there any more. */
const MISSING = "skill_not_found";

/**
 * The engine is asked once the user is in the field and what they have written begins
 * with a slash, and not for a draft that nobody has gone back to. `isAsked` is while
 * they have sent it and wait for the answer.
 */
export function useGoing(
  line: Line,
  { text, begun }: { text: string; begun: string },
  project: string | undefined,
  isHere: boolean,
  isAsked: boolean,
): Going {
  const known = useSkills(project);
  const own = ownPart(text, begun);
  const isWanted = isHere && own.trimStart().startsWith("/");
  useEffect(() => {
    if (isWanted) void look(project);
  }, [isWanted, project]);

  const { skills, isLooking, problem } = known;
  const meant = skillFor(line, own, skills);
  const entry = meant === "gone" ? undefined : meant;
  const sent = nameFirst(text, begun);
  const asks = useRef(0);
  const [answer, setAnswer] = useState<{
    number: number;
    of: Skills["skills"];
    measured: Measured;
  }>();
  const measured = answer?.measured;
  const isOfThis =
    entry !== undefined &&
    measured !== undefined &&
    isSame(measured.skill, entry.skill);
  // Without a place for what the user writes, it is as long whatever they write.
  const isMeasured =
    isOfThis &&
    answer?.of === skills &&
    (measured.text === sent || measured.size?.filled_in === false);
  const isShort = entry !== undefined && !isLong(entry);
  const toMeasure =
    isWanted && isShort && !isMeasured ? entry.skill : undefined;
  const pause = isOfThis && !isAsked ? PAUSE_MS : 0;
  const wasMissing = isOfThis && measured.problem === MISSING;
  useEffect(() => {
    if (!toMeasure) return;
    const timer = setTimeout(() => {
      const number = ++asks.current;
      void measure(project, sent, toMeasure).then((measured) => {
        // So the list is out of date. Asked once, or it could go on forever.
        if (measured.problem === MISSING && !wasMissing) void look(project);
        // One that took longer than the next has nothing new to say.
        setAnswer((now) =>
          now && now.number > number ? now : { number, of: skills, measured },
        );
      });
    }, pause);
    return () => clearTimeout(timer);
  }, [toMeasure, project, sent, skills, pause, wasMissing]);

  const name = nameIn(own);
  const fate = fateOf(name, known, meant, measured);
  const isKnown = !isLooking && (skills ?? problem) !== undefined;
  const isSettled = isWanted && isKnown && (!isShort || isMeasured);
  const isGood = isWanted && problem === undefined && fate.is !== "refused";
  return {
    known,
    fate,
    named: namedBy(fate),
    entry,
    isSettled,
    isSure: name === undefined || (isSettled && isGood),
    retry() {
      if (!isGood) void look(project);
    },
  };
}

/** Why it can't be sent like this, or undefined if it can. */
export function whatStopsIt(name: string, fate: Fate): string | undefined {
  if (fate.is === "gone") return SKILLS.gone;
  if (fate.is === "long") return isTooLong(name);
  return fate.is === "refused" ? explainCode(fate.code) : undefined;
}

/** Said before it is sent. Nothing for a text that is only text. */
export function GoingLine({
  own,
  going: { known, fate },
  due,
  isWaiting,
  isNew,
}: {
  own: string;
  going: Going;
  /** Who gets the message. */
  due: readonly Participant[];
  /** The user has sent it, and nobody knows yet what its first word is. */
  isWaiting: boolean;
  /** They sent it before this was here, so they have to send it once more. */
  isNew: boolean;
}) {
  const address = useSetting("litellm.address") ?? null;
  const isLate = useIsLate(isWaiting);
  const name = nameIn(own);
  const said = (size: string): string | undefined => {
    if (name === undefined) return undefined;
    if (isLate) return SKILLS.waits;
    if (fate.is === "unsure") return goesWithout(name);
    if (fate.is !== "goes") return whatStopsIt(name, fate);
    const { entry } = fate;
    const all = known.skills ?? [];
    const isOne = all.filter(({ skill }) => skill.name === name).length === 1;
    const isMine = entry.skill.folder_id === null;
    return goesAlong(
      name,
      isMine && isOne ? undefined : whereFrom(entry, all, "sentence"),
      size,
      due.length === 0
        ? undefined
        : whoGetsIt(
            due.map(({ agent: { provider } }) => ({ provider, address })),
          ),
    );
  };
  const words = said(fate.is === "goes" ? fate.size : "");
  const again = isNew && !isLate ? ` ${SKILLS.again}` : "";
  const hint = fate.is === "goes" ? fate.entry.hint : null;
  // Not once more for every KB that somebody writes.
  const about = words && `${said("")}${again}`;
  const say = useEffectEvent(() =>
    announce(`${words}${again}${hint ? ` ${wants(hint)}` : ""}`),
  );
  useEffect(() => {
    if (about !== undefined) say();
  }, [about]);
  return (
    words !== undefined && (
      <p className="note going">
        {words}
        {again && <strong>{again}</strong>}
      </p>
    )
  );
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
