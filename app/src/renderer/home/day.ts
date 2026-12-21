// What the home screen shows at this time of day: one of twelve pictures, and one
// of twelve greetings. Each of the two changes once a day, on a cycle of its own.
// A day begins at five in the morning, so nothing changes at midnight.

import type { SettingValues } from "@goober/protocol";

export type Time = "morning" | "afternoon" | "evening" | "night";
export type Scene = "valley" | "coast" | "lake";
export type Picture = `${Scene}-${Time}`;
/** The setting: one of the scenes, another one each day, or no picture. */
export type SceneChoice = SettingValues["look.home_scene"];

const TIMES: readonly Time[] = ["morning", "afternoon", "evening", "night"];
export const SCENES: readonly Scene[] = ["valley", "coast", "lake"];

/** The first hour of each, on the clock of this Mac. */
const DAY_BEGINS = 5;
const NOON = 12;
const EVENING_BEGINS = 17;
const NIGHT_BEGINS = 21;

export function timeOf(now: Date): Time {
  const hour = now.getHours();
  if (hour < DAY_BEGINS || hour >= NIGHT_BEGINS) return "night";
  if (hour < NOON) return "morning";
  return hour < EVENING_BEGINS ? "afternoon" : "evening";
}

const DAY = 86_400_000;

/**
 * Which day of the year it is. It goes by the date and not by the hours since
 * New Year, of which one is missing or too many while the clocks are changed.
 */
export function dayOf(now: Date): number {
  const before = now.getHours() < DAY_BEGINS ? 1 : 0;
  const day = new Date(
    Date.UTC(now.getFullYear(), now.getMonth(), now.getDate() - before),
  );
  return (day.getTime() - Date.UTC(day.getUTCFullYear(), 0, 0)) / DAY;
}

/** Undefined when the user wants none. */
export function pictureFor(
  now: Date,
  choice: SceneChoice,
): Picture | undefined {
  if (choice === "none") return undefined;
  const time = timeOf(now);
  const turn = (dayOf(now) + TIMES.indexOf(time)) % SCENES.length;
  const scene = choice === "rotate" ? (SCENES[turn] ?? "valley") : choice;
  return `${scene}-${time}`;
}

/** What comes before the name of the user and what comes after it. */
export type Greeting = readonly [before: string, after: string];

const GREETINGS: Record<Time, readonly [Greeting, Greeting, Greeting]> = {
  morning: [
    ["Good morning", ". What are we working out?"],
    ["Morning", ". Where should we start?"],
    ["Good morning", ". What has your attention today?"],
  ],
  afternoon: [
    ["Good afternoon", ". What are we working out?"],
    ["Hi", ". Ready for the next one?"],
    ["Afternoon", ". Where were we?"],
  ],
  evening: [
    ["Good evening", ". What are we working out?"],
    ["Evening", ". One more idea before you go?"],
    ["Good evening", ". What is still on your mind?"],
  ],
  night: [
    ["Still up", "? What are we working out?"],
    ["Hi", ". It is quiet now. What are you thinking about?"],
    ["Late one", "? Let's get it out of your head."],
  ],
};

export function greetingFor(now: Date): Greeting {
  const day = dayOf(now);
  const all = GREETINGS[timeOf(now)];
  // One step more every three days, or each scene would have its own greeting.
  return all[(day + Math.floor(day / all.length)) % all.length] ?? all[0];
}
