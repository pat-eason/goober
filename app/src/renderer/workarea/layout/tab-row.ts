// What a row of tabs shows in the room that it has. The same width and the same
// tabs always look the same: nothing here knows how wide the row was before.
//
// Every tab keeps its icon. The one in front keeps its name. The other names are
// given back one after the other, those of the tabs that were used last first.
// Tabs leave the row only when not even their icons fit.

export interface RowTab {
  id: string;
  /** Pixels of its whole name. */
  name: number;
  /** Pixels of what stands after the name and is never cut, such as "ended". */
  after: number;
  /** It has a button to close it. */
  closes: boolean;
  /** It waits for the user, so it is the last one to leave the row. */
  waits: boolean;
}

/** In pixels. The style sheet has the same ones: see tab-row.tsx. */
export interface RowSizes {
  /** A tab that is only its icon. */
  icon: number;
  /** What a name needs around it, beside the icon. */
  gap: number;
  close: number;
  /** The least of a name that says anything. */
  shortName: number;
  /** The most that a name gets, however much room there is. */
  longName: number;
  /** The button for the tabs that are not in the row. */
  more: number;
}

export interface ShownTab {
  id: string;
  width: number;
  name: "whole" | "cut" | "none";
}

export interface TabRow {
  tabs: ShownTab[];
  /** In the order that they would have in the row. */
  hidden: string[];
}

export function fitTabs(
  tabs: readonly RowTab[],
  /** The ids of the tabs, the one used last first. Any can be missing. */
  used: readonly string[],
  front: string | null,
  width: number,
  sizes: RowSizes,
): TabRow {
  const least = ({ closes }: RowTab) => sizes.icon + (closes ? sizes.close : 0);
  const named = (tab: RowTab, name: number) =>
    least(tab) + sizes.gap + name + tab.after;
  const whole = (tab: RowTab) => named(tab, Math.min(tab.name, sizes.longName));
  const short = (tab: RowTab) =>
    named(tab, Math.min(tab.name, sizes.shortName));

  const isFront = ({ id }: RowTab) => id === front;
  const rank = (tab: RowTab) => {
    if (isFront(tab)) return -1;
    const at = used.indexOf(tab.id);
    return at < 0 ? used.length : at;
  };
  // Those that were never used keep the order that they stand in.
  const byUse = [...tabs].sort((a, b) => rank(a) - rank(b));

  const widths = new Map(
    tabs.map((tab) => [tab.id, isFront(tab) ? whole(tab) : least(tab)]),
  );
  const taken = () => [...widths.values()].reduce((sum, it) => sum + it, 0);
  let room = width - taken();
  if (room < 0) {
    room -= sizes.more;
    const leaving = byUse.filter((tab) => !isFront(tab)).reverse();
    for (const waits of [false, true])
      for (const tab of leaving) {
        if (room >= 0 || tab.waits !== waits) continue;
        room += widths.get(tab.id) ?? 0;
        widths.delete(tab.id);
      }
  }

  const shown = new Map<string, ShownTab>();
  for (const tab of byUse) {
    const { id } = tab;
    const base = widths.get(id);
    if (base === undefined) continue;
    const isWhole = tab.name <= sizes.longName;
    if (isFront(tab)) {
      // Alone, and there is still too little room.
      const now = Math.max(least(tab), base + Math.min(0, room));
      room = Math.max(0, room);
      const name = isWhole && now === base ? "whole" : "cut";
      shown.set(id, { id, width: now, name });
      continue;
    }
    const more = whole(tab) - base;
    if (more <= room) {
      room -= more;
      shown.set(id, {
        id,
        width: base + more,
        name: isWhole ? "whole" : "cut",
      });
    } else if (short(tab) - base <= room) {
      shown.set(id, { id, width: base + room, name: "cut" });
      room = 0;
    } else shown.set(id, { id, width: base, name: "none" });
  }
  const row = tabs.flatMap(({ id }) => shown.get(id) ?? []);
  const hidden = tabs.filter(({ id }) => !shown.has(id)).map(({ id }) => id);
  return { tabs: row, hidden };
}
