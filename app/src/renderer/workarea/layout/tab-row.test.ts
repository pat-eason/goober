import { expect, test } from "vitest";
import { seeded } from "../testing/layouts.ts";
import { fitTabs, type RowSizes, type RowTab, type TabRow } from "./tab-row.ts";

const SIZES: RowSizes = {
  icon: 36,
  gap: 8,
  close: 20,
  longName: 200,
  more: 70,
  count: 30,
};
const SHORT = 56;

const tab = (id: string, name = 80, more: Partial<RowTab> = {}): RowTab => ({
  id,
  name,
  short: SHORT,
  after: 0,
  closes: false,
  waits: false,
  ...more,
});

/** Such as `a+ b~ c 2`: whole, cut, only an icon, and how many are not there. */
const drawn = ({ tabs, hidden }: TabRow): string =>
  [
    ...tabs.map(
      ({ id, name }) => id + { whole: "+", cut: "~", none: "" }[name],
    ),
    ...(hidden.length > 0 ? [String(hidden.length)] : []),
  ].join(" ");

const fourteen = [..."abcdefghijklmn"].map((id) => tab(id));

test("tab_row_overflow: names come back one by one, and then they all grow", () => {
  const used = ["h", "b", "m"];
  const at = (width: number) =>
    drawn(fitTabs(fourteen, used, "d", width, SIZES));
  // 14 icons, and all of the name in front.
  const least = 14 * 36 + 88;
  expect(at(least)).toBe("a b c d+ e f g h i j k l m n");
  expect(at(least + 63)).toBe("a b c d+ e f g h i j k l m n");
  expect(at(least + 64)).toBe("a b c d+ e f g h~ i j k l m n");
  expect(at(least + 88)).toBe("a b c d+ e f g h+ i j k l m n");
  expect(at(least + 2 * 64)).toBe("a b~ c d+ e f g h~ i j k l m n");
  expect(at(least + 2 * 88)).toBe("a b+ c d+ e f g h+ i j k l m n");
  expect(at(least + 3 * 64)).toBe("a b~ c d+ e f g h~ i j k l m~ n");
  // Then in the order of the row.
  expect(at(least + 5 * 64)).toBe("a~ b~ c~ d+ e f g h~ i j k l m~ n");
  expect(at(least + 13 * 64)).toBe("a~ b~ c~ d+ e~ f~ g~ h~ i~ j~ k~ l~ m~ n~");
  expect(at(least + 13 * 88)).toBe("a+ b+ c+ d+ e+ f+ g+ h+ i+ j+ k+ l+ m+ n+");
  // The icons, and as much of the name in front as says something.
  expect(at(least - 1)).toBe("a b c d~ e f g h i j k l m n");
  expect(at(least - 24)).toBe("a b c d~ e f g h i j k l m n");
  expect(at(least - 25)).toBe("a b c d~ e f g h i j k m 2");
});

test("tab_row_overflow: what was used longest ago leaves first, and what waits last", () => {
  const tabs = fourteen.map((it) => ({ ...it, waits: it.id === "n" }));
  const used = ["h", "b", "m"];
  const at = (width: number) => fitTabs(tabs, used, "d", width, SIZES);
  const seen = (width: number) =>
    at(width)
      .tabs.map(({ id }) => id)
      .join("");
  // The front with its name, the button, and so many icons.
  const room = (icons: number) => 124 + 70 + icons * 36;
  expect(seen(room(6))).toBe("abcdhmn");
  expect(seen(room(4))).toBe("bdhmn");
  expect(seen(room(3))).toBe("bdhn");
  expect(seen(room(1))).toBe("dn");
  expect(seen(room(0))).toBe("d");
  expect(at(room(0)).hidden).toHaveLength(13);
});

test("a long name gives way to the others", () => {
  const tabs = [tab("a"), tab("b", 190), tab("c", 60), tab("d", 150)];
  const at = (width: number) =>
    fitTabs(tabs, [], "a", width, SIZES).tabs.map(({ width }) => width - 44);
  const all = 4 * 44 + 80;
  expect(at(all + 190 + 60 + 150)).toEqual([80, 190, 60, 150]);
  expect(at(all + 170 + 60 + 150)).toEqual([80, 170, 60, 150]);
  expect(at(all + 100 + 60 + 100)).toEqual([80, 100, 60, 100]);
  expect(at(all + 58 + 58 + 58)).toEqual([80, 58, 58, 58]);
  // What cannot be shared is left over.
  expect(at(all + 101 + 60 + 100)).toEqual([80, 100, 60, 100]);
});

test("the tab in front keeps the beginning of its name, however long it is", () => {
  const tabs = [tab("a", 500), tab("b", 40), tab("c", 90, { closes: true })];
  const row = (width: number, front: string) =>
    fitTabs(tabs, [], front, width, SIZES);
  // A very long one leaves room for the others.
  expect(row(1000, "a").tabs[0]).toEqual({ id: "a", width: 244, name: "cut" });
  expect(row(1000, "c").tabs[2]).toEqual({
    id: "c",
    width: 154,
    name: "whole",
  });
  // It gives way before another tab has to leave.
  expect(drawn(row(226, "c"))).toBe("a b c+");
  expect(drawn(row(225, "c"))).toBe("a b c~");
  expect(drawn(row(192, "c"))).toBe("a b c~");
  expect(drawn(row(191, "c"))).toBe("c~ 2");
  expect(row(150, "c").tabs).toEqual([{ id: "c", width: 120, name: "cut" }]);
  expect(fitTabs([], [], null, 100, SIZES)).toEqual({
    tabs: [],
    hidden: [],
    isTight: false,
  });
});

test("narrow_pane_keeps_buttons: words go first, then the name, then the button to close", () => {
  const front = { closes: true, after: 24, short: 57 };
  const tabs = [tab("a"), tab("b"), tab("c", 80, front)];
  const at = (width: number) => {
    const {
      tabs: shown,
      hidden,
      isTight,
    } = fitTabs(tabs, [], "c", width, SIZES);
    expect(hidden).toEqual(["a", "b"]);
    return [shown[0]?.name, shown[0]?.width, isTight];
  };
  // Its icon, the button to close it, what is never cut, and a third of what
  // says something. Then the button for the others.
  const least = 36 + 20 + 8 + 24 + 19;
  expect(at(least + 70)).toEqual(["cut", least, false]);
  expect(at(least + 69)).toEqual(["cut", least + 39, true]);
  expect(at(least + 30)).toEqual(["cut", least, true]);
  expect(at(least + 29)).toEqual(["none", 56, true]);
  expect(at(56 + 30)).toEqual(["none", 56, true]);
  expect(at(56 + 29)).toEqual(["none", 36, true]);
  expect(at(0)).toEqual(["none", 36, true]);
  // One that is alone needs no room for others.
  const alone = [tab("a", 80, { closes: true })];
  expect(fitTabs(alone, [], "a", 100, SIZES)).toEqual({
    tabs: [{ id: "a", width: 100, name: "cut" }],
    hidden: [],
    isTight: false,
  });
});

test("a name that is short needs no more room than it has", () => {
  const tabs = [tab("a"), tab("b", 20), tab("c", 20, { after: 30 })];
  const width = 124 + 72 + 28 + 58;
  expect(drawn(fitTabs(tabs, [], "a", width, SIZES))).toBe("a+ b+ c+");
  expect(drawn(fitTabs(tabs, [], "a", width - 1, SIZES))).toBe("a+ b+ c");
});

test("tab_row_overflow: any tabs at any width, and the same again", () => {
  const random = seeded(7);
  const upTo = (most: number) => Math.floor(random() * most);
  for (let round = 0; round < 2_000; round++) {
    const count = 1 + upTo(48);
    const tabs = Array.from({ length: count }, (_, at) =>
      tab(String(at), 5 + upTo(300), {
        after: random() < 0.2 ? 40 : 0,
        closes: random() < 0.3,
        waits: random() < 0.2,
      }),
    );
    const used = tabs
      .filter(() => random() < 0.5)
      .map(({ id }) => id)
      .sort(() => random() - 0.5);
    const front = String(upTo(count));
    const width = SIZES.icon + SIZES.count + upTo(1_400);
    const row = fitTabs(tabs, used, front, width, SIZES);
    // Wide, narrow and back again makes no difference.
    fitTabs(tabs, used, front, 2_000, SIZES);
    expect(fitTabs(tabs, used, front, width, SIZES)).toEqual(row);

    const by = new Map(tabs.map((it) => [it.id, it]));
    const sum = row.tabs.reduce((all, { width }) => all + width, 0);
    const button = row.isTight ? SIZES.count : SIZES.more;
    const more = row.hidden.length > 0 ? button : 0;
    if (row.isTight) expect(row.hidden.length).toBe(count - 1);
    // What comes after the tabs is never pushed out of the pane.
    expect(sum + more).toBeLessThanOrEqual(width);
    expect(row.tabs.length + row.hidden.length).toBe(count);

    const left = width - more - sum;
    // Nobody has a longer name than one that was cut, beside the one in front.
    const behind = row.tabs.filter(({ id }) => id !== front);
    const nameIn = ({ id, width }: (typeof behind)[number]) => {
      const { after, closes } = by.get(id) as RowTab;
      const beside = SIZES.icon + (closes ? SIZES.close : 0) + SIZES.gap;
      return width - beside - after;
    };
    const cut = behind.filter(({ name }) => name === "cut").map(nameIn);
    for (const each of behind)
      if (each.name !== "none" && cut.length > 0)
        expect(nameIn(each)).toBeLessThanOrEqual(Math.min(...cut));
    for (const { id, name } of row.tabs) {
      if (name !== "none") continue;
      // Not even a short name would have fitted.
      const { name: whole, after } = by.get(id) as RowTab;
      expect(left).toBeLessThan(SIZES.gap + after + Math.min(whole, SHORT));
    }
    if (row.hidden.length === 0) continue;
    // Not even the icons would have fitted.
    const icons = tabs.reduce((all, { id, name, after, closes }) => {
      const kept = id === front ? SIZES.gap + after + Math.min(name, SHORT) : 0;
      return all + SIZES.icon + (closes ? SIZES.close : 0) + kept;
    }, 0);
    expect(icons).toBeGreaterThan(width);
    // Something waits in the row only once nothing else could leave it.
    const isWaiting = (id: string) => by.get(id)?.waits === true;
    if (row.hidden.some(isWaiting))
      expect(row.tabs.every(({ id }) => id === front || isWaiting(id))).toBe(
        true,
      );
  }
});
