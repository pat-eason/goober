// What waits for the user and what is at work, in each tab and in each place, as
// the engine says it and from nothing else. No output of a program, no title and
// no file can change a mark.
//
// The engine sends no message when it changes. So it is asked again after
// everything that can change it. The tabs, the sidebar and Home all read this.

import type {
  Place,
  PlaceMarks,
  WaitingMark,
  WorkLayoutChanged,
} from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { readAll } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { thingOf } from "../layout/tree.ts";
import { placeKey } from "./area.ts";

/** By what the tab shows: see `thingOf`. */
export type Marks = ReadonlyMap<string, WaitingMark>;

/** What goes on in all tabs of a place together. */
export interface Activity {
  /** Tabs that wait for the user, as many as have the amber mark. */
  waiting: number;
  /** Tabs where nobody can tell. */
  unsure: number;
  /** Coding agents at work. */
  runs: number;
  terminals: number;
}

interface PlaceState {
  marks: Marks;
  activity: Activity;
}

const NOTHING: PlaceState = {
  marks: new Map(),
  activity: { waiting: 0, unsure: 0, runs: 0, terminals: 0 },
};

const ABOUT = [
  "coding_run",
  "burst",
  "decision",
  "terminal",
  "session",
  "thread",
];
/** The inbox changes when something that was put off is due again. */
const LIVE = ["coding_run.question", "inbox.changed", "work_layout.changed"];
const TOGETHER_MS = 60;

const text = (value: unknown): string | undefined =>
  typeof value === "string" ? value : undefined;

/** Undefined when the message doesn't say, and then it can be any of them. */
function projectOf(message: Delivery): string | undefined {
  const ofSession = (id = "") => readAll("sessions").get(id)?.project_id;
  if (message.push === "live" && message.kind === "work_layout.changed") {
    const { place } = message.payload as WorkLayoutChanged;
    if (place === "home") return undefined;
    return "new" in place ? place.new : ofSession(place.session);
  }
  if (message.push !== "event") return undefined;
  const { data, entity_id, entity_type } = message;
  return (
    text(data.project_id) ??
    ofSession(entity_type === "session" ? entity_id : text(data.session_id))
  );
}

export const activityOf = ({
  tabs,
  runs_working,
  terminals_running,
}: PlaceMarks): Activity => {
  const waiting = tabs.filter((mark) => "waiting" in mark).length;
  return {
    waiting,
    unsure: tabs.length - waiting,
    runs: runs_working,
    terminals: terminals_running,
  };
};

const keyOf = (place: Place | null): string =>
  place === null ? "nowhere" : placeKey(place);

class ProjectMarks {
  readonly #asked: Asked<ReadonlyMap<string, PlaceState>>;
  /** As the engine said it, to tell whether a place has changed. */
  #said = new Map<string, string>();

  constructor(project: string) {
    this.#asked = new Asked(
      async () =>
        this.#keep(await call("work_layout.marks", { project_id: project })),
      (message) =>
        (message.push === "live"
          ? LIVE.includes(message.kind)
          : message.push === "event" && ABOUT.includes(message.entity_type)) &&
        (projectOf(message) ?? project) === project,
      TOGETHER_MS,
    );
    this.watch = this.#asked.watch;
  }

  readonly watch: Asked<unknown>["watch"];

  /** Null for what has no tab anywhere. */
  readonly of = (place: Place | null): PlaceState =>
    this.#asked.now()?.get(keyOf(place)) ?? NOTHING;

  /** Where nothing is new it stays the same object, and nobody draws again. */
  #keep(found: readonly PlaceMarks[]): ReadonlyMap<string, PlaceState> {
    const before = this.#asked.now();
    const said = new Map<string, string>();
    const places = new Map<string, PlaceState>();
    for (const each of found) {
      const key = keyOf(each.place);
      const words = JSON.stringify(each);
      const old = this.#said.get(key) === words ? before?.get(key) : undefined;
      said.set(key, words);
      places.set(
        key,
        old ?? {
          marks: new Map(each.tabs.map((mark) => [thingOf(mark), mark])),
          activity: activityOf(each),
        },
      );
    }
    this.#said = said;
    return places;
  }
}

const projects = new Map<string, ProjectMarks>();
const ignore = () => () => {};

function marksOf(project: string): ProjectMarks {
  const marks = projects.get(project) ?? new ProjectMarks(project);
  projects.set(project, marks);
  return marks;
}

/** Nothing goes on where there is no project. */
function usePlace<T>(
  place: Place | null,
  project: string | undefined,
  part: (state: PlaceState) => T,
): T {
  const marks = project === undefined ? undefined : marksOf(project);
  const read = () => part(marks?.of(place) ?? NOTHING);
  return useSyncExternalStore(marks?.watch ?? ignore, read, read);
}

/** Those of the tabs in one place, or with null of what has no tab. */
export const useMarks = (
  place: Place | null,
  project: string | undefined,
): Marks => usePlace(place, project, ({ marks }) => marks);

export const useActivity = (
  place: Place,
  project: string | undefined,
): Activity => usePlace(place, project, ({ activity }) => activity);

/**
 * What goes on in a project and in none of the sessions that have a row: beside the
 * page of a new one, without a tab, or in one that is `hidden`. What waits there is
 * left out: the row of the project has a button for whatever waits in it.
 */
export function useOutsideSessions(
  project: string,
  hidden: readonly { id: string }[],
): Activity {
  const marks = marksOf(project);
  const read = () => {
    const places: (Place | null)[] = [
      { new: project },
      null,
      ...hidden.map(({ id }) => ({ session: id })),
    ];
    const sum = (part: "unsure" | "runs" | "terminals") =>
      places.reduce((all, place) => all + marks.of(place).activity[part], 0);
    return `${sum("unsure")} ${sum("runs")} ${sum("terminals")}`;
  };
  const found = useSyncExternalStore(marks.watch, read, read);
  const [unsure = 0, runs = 0, terminals = 0] = found.split(" ").map(Number);
  return { waiting: 0, unsure, runs, terminals };
}

/**
 * What waits in the tabs of these sessions, as `thingOf` writes it. It is the same
 * object for as long as nothing of it changes.
 */
export function useThingsWaitingIn(
  sessions: readonly { id: string }[],
  project: string,
): ReadonlySet<string> {
  const marks = marksOf(project);
  const read = () =>
    sessions
      .flatMap(({ id }) => [...marks.of({ session: id }).marks])
      .flatMap(([thing, mark]) => ("waiting" in mark ? [thing] : []))
      .join(" ");
  const things = useSyncExternalStore(marks.watch, read, read);
  return useMemo(() => new Set(things.split(" ")), [things]);
}

/** Tabs that wait in any of these sessions of a project. */
export function useWaitingIn(
  sessions: readonly { id: string }[],
  project: string,
): number {
  const marks = marksOf(project);
  const read = () =>
    sessions.reduce(
      (all, { id }) => all + marks.of({ session: id }).activity.waiting,
      0,
    );
  return useSyncExternalStore(marks.watch, read, read);
}
