// The models that Goober knows by name. They come with the app, so the list gets
// old, and this says how old it is. Nobody is asked for a newer one.

import type { ListedModel } from "@goober/protocol";
import {
  BEHIND,
  type Company,
  isPlan,
  type PlanId,
} from "../settings/providers.ts";

/** Whoever has a list of ours: a company, or a plan of one. */
export type Source = Company | PlanId;

/** What a plan pays for has no price. */
export type KnownModel = Omit<ListedModel, "rates"> & {
  rates: ListedModel["rates"] | null;
};

/** By where they come from, in the order in which people see them. */
export type KnownModels = Readonly<
  Partial<Record<Source, readonly KnownModel[]>>
>;

/** One of them, with where it comes from. */
export interface Found {
  provider: Source;
  model: KnownModel;
}

/** "GPT-6.2 Sol" is `["gpt", "6", "2", "sol"]`. */
const partsOf = (text: string): string[] =>
  text.toLowerCase().match(/[a-z]+|\d+/g) ?? [];

/** Whether all of `some` is in `whole`, in this order. */
function isIn(some: readonly string[], whole: readonly string[]): boolean {
  let at = 0;
  for (const part of whole) if (part === some[at]) at++;
  return at === some.length;
}

/** Less than this can mean anything. */
const SHORTEST = 3;

/**
 * Which model somebody means who has typed what it is called and not its id.
 * Undefined where nothing fits, and for an id that is in the list. It is one from
 * `sources`, and the first of these that has one: nobody is led to a plan that
 * they don't use.
 */
export function meantModel(
  typed: string,
  known: KnownModels,
  sources: readonly Source[],
): Found | undefined {
  const text = typed.trim();
  const parts = partsOf(text);
  if (text.length < SHORTEST || parts.length === 0) return undefined;
  const lists = sources.map((provider) =>
    (known[provider] ?? []).map((model): Found => ({ provider, model })),
  );
  if (lists.flat().some(({ model }) => model.id === text)) return undefined;
  for (const list of lists) {
    const fitting = list.filter(({ model }) =>
      isIn(parts, partsOf(model.name)),
    );
    const found =
      // "Claude Opus 5" is one of its own, and in the name of "Claude Opus 5.5".
      fitting.find(
        ({ model }) => partsOf(model.name).length === parts.length,
      ) ??
      fitting.find(({ model }) => model.usual) ??
      fitting[0];
    if (found) return found;
  }
  return undefined;
}

/** What a model is called, or its id for one that Goober doesn't know. */
export function modelName(
  known: KnownModels | undefined,
  provider: string,
  id: string,
): string {
  // A plan takes the ids of its company as well, and lists only the newest.
  const lists = [provider, ...(isPlan(provider) ? [BEHIND[provider]] : [])];
  for (const list of lists) {
    const model = known?.[list as Source]?.find((model) => model.id === id);
    if (model) return model.name;
  }
  return id;
}

/** Rows of a group at first. More of them would only have to be read. */
const FEW = 4;

/**
 * The usual one, and the newest of each line such as Opus or Haiku. The rest is
 * one click away.
 */
export function firstModels(models: readonly KnownModel[]): KnownModel[] {
  const usualFirst = models.toSorted((a, b) => +b.usual - +a.usual);
  const lines = new Set<string>();
  const first = usualFirst.filter(({ name }) => {
    const line = name.replace(/[\d.]+/g, "").trim();
    return !lines.has(line) && lines.add(line);
  });
  return first.slice(0, FEW);
}

/** The day of the newest price among them, such as `2026-12-15`. */
export const newestDay = (models: readonly KnownModel[]): string | undefined =>
  models
    .map(({ as_of }) => as_of)
    .toSorted()
    .at(-1);

const DAY_MS = 86_400_000;

/** How many days ago that was, where the user is. A clock can be behind. */
export function daysSince(day: string, now: Date): number {
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
  return Math.max(0, Math.round((today - Date.parse(day)) / DAY_MS));
}

/** From so many days on the list says that it is old. */
export const OLD_AFTER_DAYS = 60;

/**
 * "December 15", which is the same day everywhere. In another year with that
 * year.
 */
export const showDay = (day: string, now: Date): string =>
  new Intl.DateTimeFormat("en-US", {
    month: "long",
    day: "numeric",
    ...(day.startsWith(`${now.getFullYear()}-`) ? {} : { year: "numeric" }),
    timeZone: "UTC",
  }).format(Date.parse(day));
