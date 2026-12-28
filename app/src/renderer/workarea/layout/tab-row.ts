// What a row of tabs shows in the room that it has. The same width and the same
// tabs always look the same: nothing here knows how wide the row was before.
//
// Every tab keeps its icon, and the one in front the beginning of its name. Then
// the one in front gets all of it, and the others the beginning of theirs, those
// that were used last first. What is left they share, so that the longest names are
// cut and the short ones are whole. Tabs leave the row only when not even their icons
// fit. In a pane that is narrower still the one in front is only its icon too, so
// that the buttons after the tabs always have their room.

export interface RowTab {
  id: string;
  /** Pixels of its whole name. */
  name: number;
  /** Pixels of the least of it that says anything. */
  short: number;
  /** Pixels of what stands after the name and is never cut, such as "ended". */
  after: number;
  /** It has a button to close it. */
  closes: boolean;
  /** It waits for the user, so it is the last one to leave the row. */
  waits: boolean;
}

/** In pixels. The style sheet gets the same ones: see ../tab-row.tsx. */
export interface RowSizes {
  /** A tab that is only its icon. */
  icon: number;
  /** What a name needs around it, beside the icon. */
  gap: number;
  close: number;
  /** The most that a name gets, however much room there is. */
  longName: number;
  /** The button for the tabs that are not in the row. */
  more: number;
  /** The same button without words. */
  count: number;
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
  /** The button for them has no room for words. */
  isTight: boolean;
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
  const short = (tab: RowTab) => named(tab, Math.min(tab.name, tab.short));
  /** With less of its name than this it only looks broken. */
  const scrap = (tab: RowTab) => named(tab, Math.min(tab.name, tab.short / 3));

  const isFront = ({ id }: RowTab) => id === front;
  const rank = (tab: RowTab) => {
    if (isFront(tab)) return -1;
    const at = used.indexOf(tab.id);
    return at < 0 ? used.length : at;
  };
  // Those that were never used keep the order that they stand in.
  const byUse = [...tabs].sort((a, b) => rank(a) - rank(b));

  const widths = new Map(
    tabs.map((tab) => [tab.id, isFront(tab) ? short(tab) : least(tab)]),
  );
  const taken = () => [...widths.values()].reduce((sum, it) => sum + it, 0);
  let room = width - taken();
  let isTight = false;
  if (room < 0 && tabs.length > 1) {
    room -= sizes.more;
    const leaving = byUse.filter((tab) => !isFront(tab)).reverse();
    for (const waits of [false, true])
      for (const tab of leaving) {
        if (room >= 0 || tab.waits !== waits) continue;
        room += widths.get(tab.id) ?? 0;
        widths.delete(tab.id);
      }
    const first = byUse.find(isFront);
    isTight = first !== undefined && short(first) + room < scrap(first);
    if (isTight) room += sizes.more - sizes.count;
  }

  const shown = new Map<string, ShownTab>();
  /** Those behind that have a part of their name. */
  const begun: RowTab[] = [];
  for (const tab of byUse) {
    const { id } = tab;
    const base = widths.get(id);
    if (base === undefined) continue;
    if (!isFront(tab)) {
      const more = short(tab) - base;
      if (more > room) shown.set(id, { id, width: base, name: "none" });
      else {
        begun.push(tab);
        room -= more;
      }
      continue;
    }
    // Even alone, the one in front can have too little room for its name.
    const now = Math.max(sizes.icon, Math.min(whole(tab), base + room));
    room = Math.max(0, room - (now - base));
    // Or for anything beside its icon.
    if (now < scrap(tab)) {
      const width = now < least(tab) ? sizes.icon : least(tab);
      shown.set(id, { id, width, name: "none" });
    } else {
      const isWhole = tab.name <= sizes.longName && now === whole(tab);
      shown.set(id, { id, width: now, name: isWhole ? "whole" : "cut" });
    }
  }

  const most = longest(begun, room, sizes.longName);
  for (const tab of begun) {
    const name = lengthOf(tab, most);
    const isWhole = name === tab.name;
    shown.set(tab.id, {
      id: tab.id,
      width: named(tab, name),
      name: isWhole ? "whole" : "cut",
    });
  }
  const row = tabs.flatMap(({ id }) => shown.get(id) ?? []);
  const hidden = tabs.filter(({ id }) => !shown.has(id)).map(({ id }) => id);
  return { tabs: row, hidden, isTight };
}

/** Of its name, when none is to be longer than `most`. */
const lengthOf = ({ name, short }: RowTab, most: number): number =>
  Math.min(name, Math.max(short, most));

/** The most that a name can have when all of these share `room`. */
function longest(
  tabs: readonly RowTab[],
  room: number,
  longName: number,
): number {
  const needs = (most: number) =>
    tabs.reduce((sum, tab) => sum + lengthOf(tab, most) - lengthOf(tab, 0), 0);
  let [fits, isTooMuch] = [0, longName + 1];
  while (isTooMuch - fits > 1) {
    const middle = Math.floor((fits + isTooMuch) / 2);
    if (needs(middle) <= room) fits = middle;
    else isTooMuch = middle;
  }
  return fits;
}
