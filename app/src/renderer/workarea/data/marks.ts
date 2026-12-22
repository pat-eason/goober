// Which tabs wait for the user, as the engine says it and from nothing else. No
// output of a program, no title and no file can change a mark.
//
// The engine sends no message when it changes. So it is asked again after
// everything that can change it.

import type { Place, PlaceMarks, WaitingMark } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { thingOf } from "../layout/tree.ts";
import { placeKey } from "./area.ts";

/** By what the tab shows: see `thingOf`. */
export type Marks = ReadonlyMap<string, WaitingMark>;
const NONE: Marks = new Map();

const ABOUT = ["coding_run", "burst", "terminal", "session", "thread"];
const LIVE = ["coding_run.question", "work_layout.changed"];

/** Many events can come at once, and one answer is good for all of them. */
const TOGETHER_MS = 60;

const canChange = (message: Delivery): boolean =>
  (message.push === "event" && ABOUT.includes(message.entity_type)) ||
  (message.push === "live" && LIVE.includes(message.kind)) ||
  message.push === "subscribed";

class ProjectMarks {
  readonly #project: string;
  readonly #listeners = new Set<() => void>();
  #places = new Map<string, Marks>();
  #stop: (() => void) | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #asking = false;
  #again = false;

  constructor(project: string) {
    this.#project = project;
  }

  readonly of = (place: Place): Marks =>
    this.#places.get(placeKey(place)) ?? NONE;

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    if (this.#stop === undefined) {
      this.#stop = listen((message) => {
        if (canChange(message)) this.#soon();
      });
      void this.#ask();
    }
    return () => {
      this.#listeners.delete(changed);
      if (this.#listeners.size > 0) return;
      this.#stop?.();
      this.#stop = undefined;
      clearTimeout(this.#timer);
      this.#timer = undefined;
    };
  };

  #soon(): void {
    this.#timer ??= setTimeout(() => {
      this.#timer = undefined;
      void this.#ask();
    }, TOGETHER_MS);
  }

  async #ask(): Promise<void> {
    // What is on its way can be from before this.
    this.#again = this.#asking;
    if (this.#asking) return;
    this.#asking = true;
    try {
      const found = await call("work_layout.marks", {
        project_id: this.#project,
      });
      this.#keep(found);
    } catch {
      // There is no connection, and `subscribed` comes once there is.
    } finally {
      this.#asking = false;
    }
    if (this.#again) void this.#ask();
  }

  #keep(found: readonly PlaceMarks[]): void {
    this.#places = new Map(
      found.flatMap(({ place, tabs }) =>
        place === null
          ? []
          : [
              [
                placeKey(place),
                new Map(tabs.map((mark) => [thingOf(mark), mark])),
              ] as const,
            ],
      ),
    );
    for (const listener of this.#listeners) listener();
  }
}

const projects = new Map<string, ProjectMarks>();
const ignore = () => () => {};

/** Those of the tabs in one place. Nothing waits where there is no project. */
export function useMarks(place: Place, project: string | undefined): Marks {
  let marks = projects.get(project ?? "");
  if (marks === undefined && project !== undefined) {
    marks = new ProjectMarks(project);
    projects.set(project, marks);
  }
  const read = () => marks?.of(place) ?? NONE;
  return useSyncExternalStore(marks?.watch ?? ignore, read, read);
}
