// The parts of the drawer. Each says once what it is, with `registerDrawerPart`,
// and the drawer treats all of them alike. It shows them in the order in which
// they are named in all.ts.

import type {
  Drawer,
  DrawerPart as PartId,
  ProjectFolder,
} from "@goober/protocol";
import type { ComponentType } from "react";
import type { Area } from "../workarea/data/area.ts";

export interface MarkProps {
  /** The one that is shown. It is there and can be read. */
  folder: ProjectFolder;
  /** As it is shown, which can differ from what is stored. */
  drawer: Drawer;
}

export interface PartProps extends MarkProps {
  /** The user chose something in it. */
  choose: (change: Partial<Drawer>) => void;
  /**
   * Set while nobody has chosen this part, and Goober has opened the drawer on
   * it. One that has nothing to show leads to another one with this.
   */
  instead: ((part: PartId) => void) | undefined;
  /** What is beside the drawer, for whatever is opened from here. */
  area: Area;
  session: string;
  project: string;
}

export interface Part {
  id: PartId;
  label: string;
  Icon: ComponentType;
  Panel: ComponentType<PartProps>;
  /** After its name, also while another part is shown. See `followsFolder`. */
  Mark?: ComponentType<MarkProps>;
  /**
   * It is about the files in the folder. The folder is watched only while such a
   * part is shown, so that is when these have their marks.
   */
  followsFolder?: boolean;
}

const parts = new Map<PartId, Part>();

export function registerDrawerPart(part: Part): void {
  if (parts.has(part.id))
    throw new Error(`the part ${part.id} is there already`);
  parts.set(part.id, part);
}

export const allParts = (): Part[] => [...parts.values()];

/** A drawer can have been left on one that this Goober doesn't have. */
export const partOf = (id: PartId): Part | undefined =>
  parts.get(id) ?? allParts()[0];

/** What `part` says after its name while `shown` is on display. */
export const markOf = (part: Part, shown: Part): Part["Mark"] =>
  part.followsFolder && !shown.followsFolder ? undefined : part.Mark;
