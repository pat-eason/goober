// What the user chose last when they made a project from a repository. The form
// begins with it the next time, and says nothing about it. The engine keeps it, so
// that it is the same in every window and after the app was closed.

import type { SettingValues } from "@goober/protocol";
import { changeLastChoices, useSetting } from "../nav/data/workspace.ts";

type Habits = SettingValues["workspaces.last_choices"];

/** Only what the user has chosen is there. */
export type Habit = Habits[string];

/** As many as the engine takes. */
const MOST = 200;

const NONE: Habit = {};

export const useHabit = (repository: string): Habit =>
  useSetting("workspaces.last_choices")?.[repository] ?? NONE;

/** The project is made whether or not this is kept. */
export function keepHabit(repository: string, habit: Habit): void {
  changeLastChoices((now) => {
    const others = Object.entries(now).filter(([id]) => id !== repository);
    const mine: [string, Habit] = [
      repository,
      { ...now[repository], ...habit },
    ];
    // The ids begin with a time, so the repository that was added first goes.
    return Object.fromEntries([...others.slice(1 - MOST), mine]);
  }).catch(() => {});
}

/** From now on the form begins with what the settings say. */
export function forgetBase(repository: string): void {
  changeLastChoices((now) => {
    const { [repository]: mine, ...others } = now;
    if (mine === undefined) return now;
    const { base: _, ...rest } = mine;
    return { ...others, [repository]: rest };
  }).catch(() => {});
}

/** The user has removed the repository, and what they wrote for it goes as well. */
export const forgetHabit = (repository: string): Promise<void> =>
  changeLastChoices((now) => {
    const { [repository]: _, ...others } = now;
    return others;
  }, true);
