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

export interface PartProps {
  /** The one that is shown. It is there and can be read. */
  folder: ProjectFolder;
  /** What is beside the drawer, and keeps what is chosen in it. */
  area: Area;
  drawer: Drawer;
  /** The id of the session, for whatever is opened from here. */
  session: string;
}

export interface Part {
  id: PartId;
  label: string;
  Icon: ComponentType;
  Panel: ComponentType<PartProps>;
  /** Beside its name, and also while another part is shown. */
  Mark?: ComponentType<{ folder: ProjectFolder }>;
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
