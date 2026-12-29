import { SETTINGS, type SettingInfo } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { Delivery, EngineStatus } from "../../preload/api.ts";

/** Enough of an engine for the settings to have something to show. */
const ANSWERS: Record<string, unknown> = {
  "profile.get": { seq: 1, value: { name: null, call_me: null, about: null } },
  "limits.get": { burst_ask: null, daily_stop: "off" },
  "settings.get": {
    seq: 1,
    value: Object.fromEntries(
      Object.entries(SETTINGS).flatMap(([key, info]: [string, SettingInfo]) =>
        "default" in info ? [[key, info.default]] : [],
      ),
    ),
  },
};
const EMPTY = { seq: 1, items: [], next: null };
const loaded = Promise.withResolvers<void>();
const called: unknown[][] = [];
// What was written and not sent yet is looked for there.
vi.stubGlobal("localStorage", {
  length: 0,
  key: () => null,
  getItem: () => null,
});
vi.stubGlobal("document", { addEventListener() {} });
vi.stubGlobal("window", {
  addEventListener() {},
  goober: {
    onStatus(handler: (status: EngineStatus) => void) {
      handler({ state: "connected", version: "0", services: [] });
    },
    async invoke(method: string, params: object) {
      called.push([method, params]);
      return { result: ANSWERS[method] ?? EMPTY };
    },
    // Comes once everything is there.
    subscribe(_since: number, _handler: (message: Delivery) => void) {
      loaded.resolve();
      return () => {};
    },
    lastLook: () => null,
  },
});
const location = { hash: "" };
vi.stubGlobal("location", location);
Object.assign(window, { location });

const { SECTIONS, SETTINGS_REGISTRY, WITHOUT_CONTROL } = await import(
  "./registry.ts"
);
await loaded.promise;

/**
 * The ids of the controls that a section draws. Some are only there for whoever
 * needs them, or was led to them, so it is asked for each.
 */
function controlsIn(section: (typeof SECTIONS)[number]): string[] {
  const drawn = (rest: string[]) => {
    const html = renderToStaticMarkup(
      <>
        <section.Component rest={rest} />
        {section.pages?.map((page) => (
          <page.Component key={page.id} />
        ))}
      </>,
    );
    const ids = [...html.matchAll(/data-setting-id="([^"]*)"/g)].map(
      ([, id = ""]) => id,
    );
    expect(ids.filter(unique), section.id).toEqual(ids);
    return ids;
  };
  return ["", ...section.controls.map(({ id }) => id)]
    .flatMap((id) => drawn(id === "" ? [] : [id]))
    .filter(unique);
}

test("settings_registry_complete: each control has an entry and each entry a control", () => {
  for (const section of SECTIONS) {
    const entries = section.controls.map(({ id }) => id);
    expect(entries.length, section.id).toBeGreaterThan(0);
    expect(controlsIn(section).sort(), section.id).toEqual(entries.sort());
  }
  for (const entry of SETTINGS_REGISTRY) {
    expect(entry.label.trim(), entry.id).not.toBe("");
    expect(entry.synonyms.length, entry.id).toBeGreaterThan(0);
    for (const word of entry.synonyms) expect(word.trim()).not.toBe("");
    expect(SECTIONS.map(({ id }) => id)).toContain(entry.section);
  }
  const ids = SETTINGS_REGISTRY.map(({ id }) => id);
  expect(new Set(ids).size).toBe(ids.length);
});

test("settings_registry_complete: the list of the engine has nothing that this one lacks", () => {
  const ids = new Set(SETTINGS_REGISTRY.map(({ id }) => id));
  const later = (key: string) =>
    Object.keys(WITHOUT_CONTROL).filter((name) =>
      name.endsWith(".") ? key.startsWith(name) : key === name,
    );
  for (const key of Object.keys(SETTINGS)) {
    // In exactly one of the two, so a key leaves the list with its control.
    const places = (ids.has(key) ? 1 : 0) + later(key).length;
    expect(places, key).toBe(1);
  }
  for (const [name, reason] of Object.entries(WITHOUT_CONTROL)) {
    const keys = Object.keys(SETTINGS).filter((key) =>
      later(key).includes(name),
    );
    expect(keys.length, name).toBeGreaterThan(0);
    expect(reason, name).not.toBe("");
  }
  // And none that the engine would not know, apart from those that have a
  // method of their own.
  const own = [...ids].filter((id) => !Object.hasOwn(SETTINGS, id));
  expect(own.map((id) => id.split(".")[0]).filter(unique)).toEqual([
    "profile",
    "look",
    "keys",
  ]);
  expect(own.filter((id) => id.startsWith("look."))).toEqual(["look.standard"]);
});

test("look_registry_entries: other words for how Goober looks lead to it", () => {
  const found = (words: string) =>
    SETTINGS_REGISTRY.filter((entry) =>
      [entry.label, ...entry.synonyms].some((name) =>
        name.toLowerCase().includes(words),
      ),
    ).map(({ id }) => id);
  expect(found("dark mode")).toEqual(["look.palette"]);
  expect(found("bigger text")).toEqual(["look.size"]);
  expect(found("font")).toEqual([
    "look.font",
    "look.reading_font",
    "look.mono",
  ]);
  expect(found("line height")).toEqual([
    "look.reading_lines",
    "look.mono_lines",
  ]);
  expect(found("high contrast")).toEqual(["look.palette"]);
  expect(found("banner")).toEqual(["look.home_scene", "look.home_animate"]);
  expect(found("animation")).toEqual([
    "look.home_animate",
    "look.waiting_still",
  ]);
  expect(found("blink")).toEqual(["look.waiting_still"]);
  expect(found("no picture")).toEqual(["look.home_scene"]);
  expect(found("reset")).toContain("look.standard");
});

const unique = (each: unknown, at: number, all: unknown[]) =>
  all.indexOf(each) === at;

test("an entry does what it says: a switch switches, an action acts, the rest opens", async () => {
  for (const entry of SETTINGS_REGISTRY) {
    called.length = 0;
    location.hash = "";
    if (entry.kind === "switch") {
      // It never waits for an answer here, so whether it works does not matter.
      void entry.apply(true).catch(() => {});
      await vi.waitFor(() =>
        expect(called[0]).toEqual([
          "settings.set",
          { key: entry.id, value: true },
        ]),
      );
      expect(location.hash).toBe("");
    } else if (entry.kind === "action") {
      expect(entry.id).toBe("look.standard");
      void entry.apply();
      await vi.waitFor(() =>
        expect(called[0]).toEqual(["settings.reset", { group: "look" }]),
      );
      expect(location.hash).toBe("");
    } else {
      entry.apply();
      expect(location.hash).toBe(`#/settings/${entry.section}/${entry.id}`);
      expect(called).toEqual([]);
    }
  }
});
