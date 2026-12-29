// How Goober looks: what the user can choose, that it holds everywhere at once
// and after a restart, and that there is always a way back.

import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { SETTINGS, type SettingInfo } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { CSP } from "../src/main/bundle.ts";
import {
  PALETTE_NAMES,
  PALETTES,
  type PaletteName,
} from "../src/renderer/appearance/tokens/palettes.ts";
import {
  CODE_FONTS,
  familyOf,
  INTERFACE_FONTS,
  READING_FONTS,
} from "../src/renderer/shell/tokens/fonts.ts";
import type { Palette } from "../src/renderer/shell/tokens/palette.ts";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const LOOK = Object.entries(SETTINGS as Record<string, SettingInfo>).filter(
  ([, { group }]) => group === "look",
);
const KEYS = LOOK.map(([key]) => key);
const STANDARD = Object.fromEntries(
  LOOK.map(([key, info]) => [key, "default" in info ? info.default : null]),
);
const NAMES = Object.keys(PALETTE_NAMES) as PaletteName[];

const FAMILIES = {
  "look.font": INTERFACE_FONTS,
  "look.reading_font": READING_FONTS,
  "look.mono": CODE_FONTS,
};

type Look = Record<string, string | number | boolean>;

/** As another client would. The page hears of it from the engine. */
async function put(ws: Workspace, look: Look): Promise<void> {
  for (const [key, value] of Object.entries(look))
    await ws.call("settings.set", { key, value } as never);
}

const stored = (ws: Workspace): Promise<Look> =>
  ws.call("settings.get", { keys: KEYS } as never) as Promise<Look>;

/** What the page is drawn with. */
const drawn = (page: Page) =>
  page.evaluate(() => {
    const { style, dataset } = document.documentElement;
    const { backgroundColor, fontFamily, fontSize } = getComputedStyle(
      document.body,
    );
    return {
      ...(dataset as Record<
        "palette" | "strip" | "names" | "sessionSide" | "space",
        string
      >),
      ground: backgroundColor,
      font: fontFamily.split(",")[0]?.replaceAll('"', ""),
      size: Number.parseFloat(fontSize),
      codeSize: Number(style.getPropertyValue("--code-size")),
    };
  });

const paletteOf = async (page: Page) => (await drawn(page)).palette;

const inRgb = (hex: string): string => {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
  return `rgb(${r}, ${g}, ${b})`;
};

const control = (page: Page, id: string) =>
  page.locator(`[data-setting-id="${id}"]`);

const pick = (page: Page, id: string, name: string) =>
  control(page, id).getByText(name, { exact: true }).click();

const toast = (page: Page) => page.getByRole("region", { name: "Message" });
const backButton = (page: Page) =>
  page.getByRole("button", { name: "Back to the standard look" });

/** Something of everything, and nothing of it can be read. */
const UNREADABLE: Look = {
  "look.palette": "own",
  "look.own_base": "#ffffff",
  "look.own_track": "#ffffff",
  "look.font": "system",
  "look.reading_font": "mac:Zapf Dingbats",
  "look.mono": "menlo",
  "look.size": 12,
  "look.reading_size": 28,
  "look.mono_size": 20,
  "look.reading_lines": "loose",
  "look.mono_lines": "loose",
  "look.space": "roomy",
  "look.strip": "bottom",
  "look.names": "icons_and_names",
  "look.session_side": "right",
  "look.sidebar_width": 480,
  "look.home_scene": "none",
  "look.home_animate": false,
  "look.waiting_still": true,
};

const LOOKS_STANDARD = {
  palette: "charcoal",
  strip: "left",
  names: "icons",
  sessionSide: "left",
  space: "compact",
  ground: inRgb(PALETTES.charcoal.colors.ground),
  font: "Figtree",
  size: 14,
  codeSize: 13,
};

const LOOKS_UNREADABLE = {
  palette: "own",
  strip: "bottom",
  names: "names",
  sessionSide: "right",
  space: "roomy",
  font: "system-ui",
  size: 12,
  codeSize: 20,
};

const addressOf = (session: string) => ["projects", "session", session];

/** Where a session is with code in it, and a question that waits on the user. */
async function waiting(ws: Workspace): Promise<string[]> {
  const { session } = await ws.talk();
  await ws.script([{ text: ["Retries are **fine**: `retry(3)`."] }]);
  const say = (text: string) =>
    ws.call("session.send_message", { session_id: session, text });
  await say("Should it retry?");
  await ws.quiet(session);
  await ws.call("limits.set", { burst_ask: { micro_usd: 100 } });
  await say("And then?");
  await expect
    .poll(async () => {
      const page = await ws.call("message.list", { session_id: session });
      return page.burst?.question != null;
    })
    .toBe(true);
  return addressOf(session);
}

// Colours ------------------------------------------------------------------------------

test("palette_switch_live: each palette is there at once, without Save, and after a restart", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.open("settings", "appearance");
  let { page } = ws;
  await page.evaluate(() => {
    // What still fades from the old palette when the new one has just come.
    const fading: string[] = [];
    let changes = 0;
    Object.assign(window, { sameWindow: true, fades: () => [changes, fading] });
    new MutationObserver(() => {
      changes += 1;
      for (const each of document.getAnimations())
        fading.push(`${document.documentElement.dataset.palette} ${each.id}`);
    }).observe(document.documentElement, { attributeFilter: ["data-palette"] });
  });
  await expect(page.getByRole("button", { name: "Save" })).toHaveCount(0);
  const seen = new Set<string | undefined>();
  // The standard one comes last, because it is there already.
  for (const name of [...NAMES.slice(1), "charcoal"] as const) {
    await pick(page, "look.palette", PALETTE_NAMES[name]);
    await expect.poll(() => paletteOf(page)).toBe(name);
    const { ground } = await drawn(page);
    if (name !== "own") {
      const { colors } = PALETTES[name] as Palette;
      expect(ground).toBe(inRgb(colors.ground));
      const tokens = await page.evaluate(
        (names) =>
          names.map((token) =>
            getComputedStyle(document.documentElement).getPropertyValue(
              `--color-${token}`,
            ),
          ),
        Object.keys(colors),
      );
      expect(tokens).toEqual(Object.values(colors));
    }
    seen.add(ground);
    await expect
      .poll(async () => (await stored(ws))["look.palette"])
      .toBe(name);
  }
  expect(seen.size).toBe(NAMES.length);
  expect(await page.evaluate(() => "sameWindow" in window)).toBe(true);
  const [changes, fading] = await page.evaluate(() =>
    (window as unknown as { fades(): [number, string[]] }).fades(),
  );
  expect(changes).toBeGreaterThanOrEqual(NAMES.length);
  expect(fading).toEqual([]);

  await pick(page, "look.palette", "Paper");
  await expect
    .poll(async () => (await stored(ws))["look.palette"])
    .toBe("paper");
  await ws.restart();
  page = ws.page;
  expect(await paletteOf(page)).toBe("paper");
  await ws.open("settings", "appearance");
  await expect(page.getByRole("radio", { name: "Paper" })).toBeChecked();
});

test("palette_contrast: the page says which of the user's own colors are hard to read", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.open("settings", "appearance");
  const { page } = ws;
  const base = control(page, "look.own_base");
  await expect(base).toBeHidden();
  await pick(page, "look.palette", "Your own");
  await expect(base).toBeVisible();
  const says = page.locator(".own-says");
  await expect(says).toHaveText("Everything is easy to read.");

  await base.fill("#6d6d4a");
  await expect(says).toContainText("hard to read on cards");
  await control(page, "look.own_track").fill("#77704f");
  await expect(says).toContainText("Tracks are hard to see on panels.");
  await expect(says).toContainText("Your two colors are kept");
  // It is a warning. The user has the last word.
  await expect
    .poll(() => stored(ws))
    .toMatchObject({
      "look.palette": "own",
      "look.own_base": "#6d6d4a",
      "look.own_track": "#77704f",
    });
  expect((await drawn(page)).palette).toBe("own");

  // What has the keyboard can be seen all the same.
  await base.focus();
  await page.keyboard.press("Tab");
  const outline = await control(page, "look.own_track").evaluate(
    (input) => getComputedStyle(input).outlineColor,
  );
  expect(outline).not.toBe(inRgb("#77704f"));

  // And they are still there after a look at another palette.
  await pick(page, "look.palette", "Plum");
  await pick(page, "look.palette", "Your own");
  await expect(base).toHaveValue("#6d6d4a");
});

/**
 * Everything on the page that has a waiting colour, of whatever palette, and
 * does not say that it waits.
 */
const falselyWaiting = (page: Page, colors: string[]) =>
  page.evaluate((colors) => {
    const wrong: string[] = [];
    let right = 0;
    for (const element of document.querySelectorAll("body, body *"))
      for (const part of [undefined, "::before", "::after", "::marker"]) {
        const style = getComputedStyle(element, part);
        if (part !== undefined && style.content === "none") continue;
        const values = [
          style.color,
          style.backgroundColor,
          style.backgroundImage,
          style.borderTopColor,
          style.borderRightColor,
          style.borderBottomColor,
          style.borderLeftColor,
          style.outlineColor,
          style.textDecorationColor,
          style.caretColor,
          style.accentColor,
          style.boxShadow,
          style.fill,
          style.stroke,
        ];
        if (!values.some((value) => colors.some((it) => value.includes(it))))
          continue;
        if (element.closest("[data-waiting]")) right += 1;
        else wrong.push(`${element.outerHTML.slice(0, 120)} ${part ?? ""}`);
      }
    return { wrong, right };
  }, colors);

test("waiting_colour_only: on every screen only what waits on the user has it", async ({
  ws,
}) => {
  test.slow();
  const session = await waiting(ws);
  const { page } = ws;
  const screens = [
    ["home"],
    ["projects"],
    session,
    ["terminals"],
    ["agents"],
    ["settings", "appearance"],
    ["settings", "limits"],
  ];
  const colors = Object.values(PALETTES).map((palette) =>
    inRgb(palette.colors.waiting),
  );
  for (const palette of Object.keys(PALETTES)) {
    await put(ws, { "look.palette": palette });
    await expect.poll(() => paletteOf(page)).toBe(palette);
    for (const screen of screens) {
      await ws.open(...screen);
      const { wrong, right } = await falselyWaiting(page, colors);
      expect(wrong, `${screen} in ${palette}`).toEqual([]);
      // It does find them: the question, and the samples in the settings.
      if (screen === session || screen[1] === "appearance")
        expect(right, `${screen} in ${palette}`).toBeGreaterThan(0);
    }
  }
});

// Text ----------------------------------------------------------------------------------

test("fonts_lazy_local: only files of what is chosen are fetched, and only from the app", async ({
  ws,
}) => {
  const session = await waiting(ws);
  const { page } = ws;
  let asked: string[] = [];
  page.on("request", (request) => asked.push(request.url()));
  /** What is fetched for a page that shows text and code. */
  const fetched = async () => {
    asked = [];
    const response = await page.reload();
    await ws.goober.connected();
    await ws.open(...session);
    await expect(page.locator(".message code").first()).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    for (const url of asked)
      expect(url.startsWith("app://goober/"), url).toBe(true);
    expect(response?.headers()["content-security-policy"]).toBe(CSP);
    return asked
      .filter((url) => url.includes("/fonts/"))
      .map((url) => new URL(url).pathname.split("/")[2]);
  };
  expect(new Set(await fetched())).toEqual(
    new Set(["figtree", "jetbrains-mono"]),
  );

  await put(ws, { "look.mono": "menlo" });
  await expect
    .poll(() =>
      page.evaluate(() =>
        document.documentElement.style.getPropertyValue("--font-code"),
      ),
    )
    .toMatch(/^Menlo/);
  expect(new Set(await fetched())).toEqual(new Set(["figtree"]));

  await put(ws, { "look.font": "system" });
  await expect.poll(async () => (await drawn(page)).font).toBe("system-ui");
  expect(await fetched()).toEqual([]);
});

test("every font that can be stored is offered, and is the one that is drawn", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.open("settings", "appearance");
  const { page } = ws;
  const code = () =>
    page.evaluate(() =>
      document.documentElement.style.getPropertyValue("--font-code"),
    );
  const reading = () =>
    page
      .locator(".type-sample .text")
      .evaluate((it) => getComputedStyle(it).fontFamily);
  for (const [id, stack] of [
    ["look.font", async () => (await drawn(page)).font],
    ["look.reading_font", reading],
    ["look.mono", code],
  ] as const) {
    const seen = new Set<string | undefined>();
    for (const name of SETTINGS[id].names) {
      await put(ws, { [id]: name });
      const { name: shown } = familyOf(FAMILIES[id], name);
      await expect(control(page, id)).toHaveText(shown);
      await expect(page.getByText("isn't in this version")).toHaveCount(0);
      seen.add(await stack());
    }
    // "Same as the interface" is one that is there already.
    const { length } = SETTINGS[id].names;
    const others = id === "look.reading_font" ? length - 1 : length;
    expect(seen.size, [...seen].join("; ")).toBe(others);
  }
});

test("sizes_spacing: text and space change everywhere, and nothing is cut off", async ({
  ws,
}) => {
  test.slow();
  const session = await waiting(ws);
  await ws.open("settings", "appearance");
  const { page } = ws;
  const size = control(page, "look.size");
  await size.focus();
  await page.keyboard.press("End");
  await control(page, "look.mono_size").focus();
  await page.keyboard.press("End");
  await expect
    .poll(() => drawn(page))
    .toMatchObject({ size: 22, codeSize: 28 });
  await expect(size).toHaveAttribute("aria-valuetext", "22 pixels");
  await expect
    .poll(() => stored(ws))
    .toMatchObject({ "look.size": 22, "look.mono_size": 28 });

  const item = page.locator(".strip-item").first();
  const height = async () => (await item.boundingBox())?.height as number;
  const compact = await height();
  await pick(page, "look.space", "Roomy");
  await expect.poll(height).toBeGreaterThan(compact);

  const sticksOut = () =>
    page.evaluate(() =>
      [document.documentElement, ...document.querySelectorAll(".screen")]
        .filter(({ scrollWidth, clientWidth }) => scrollWidth > clientWidth)
        .map(({ className }) => className),
    );
  for (const [text, reading, code] of [
    [22, 28, 28],
    [18, 20, 20],
    [11, 12, 10],
  ] as const) {
    await put(ws, {
      "look.size": text,
      "look.reading_size": reading,
      "look.mono_size": code,
    });
    await expect.poll(async () => (await drawn(page)).size).toBe(text);
    for (const width of [1440, 860, 480]) {
      await toSize(ws, width, 600);
      for (const screen of [
        ["settings", "appearance"],
        session,
        ["projects"],
      ]) {
        await ws.open(...screen);
        expect(await sticksOut(), `${screen}, ${text}, ${width}`).toEqual([]);
      }
    }
  }
});

test("type_of_chats: what is read has a font, a size and lines of its own", async ({
  ws,
}) => {
  const session = await waiting(ws);
  const { page } = ws;
  await ws.open(...session);
  const look = (selector: string) =>
    page
      .locator(selector)
      .first()
      .evaluate((it) => {
        const { fontFamily, fontSize, lineHeight } = getComputedStyle(it);
        const size = Number.parseFloat(fontSize);
        return {
          font: fontFamily.split(",")[0]?.replaceAll('"', ""),
          size,
          line: Number((Number.parseFloat(lineHeight) / size).toFixed(2)),
        };
      });
  const said = ".message .text p";
  const field = ".composer textarea";
  const title = ".session-header";
  expect(await look(said)).toEqual({ font: "Figtree", size: 15, line: 1.55 });
  const around = await look(title);

  await put(ws, {
    "look.reading_font": "inter",
    "look.reading_size": 20,
    "look.reading_lines": "loose",
  });
  await expect
    .poll(() => look(said))
    .toEqual({ font: "Inter", size: 20, line: 1.75 });
  // What is written is as large as what was said.
  expect(await look(field)).toMatchObject({ font: "Inter", size: 20 });
  // Code in a sentence goes with the sentence.
  expect((await look(".message .text code")).size).toBeCloseTo(20 / 1.2, 1);
  await put(ws, { "look.mono_size": 28 });
  expect((await look(".message .text code")).size).toBeCloseTo(20 / 1.2, 1);
  // Everything around it stays, and the other way round.
  expect(await look(title)).toEqual(around);
  await put(ws, { "look.size": 22, "look.font": "ibm_plex_sans" });
  await expect.poll(async () => (await look(title)).font).toBe("IBM Plex Sans");
  expect(await look(said)).toMatchObject({ font: "Inter", size: 20 });
  // Unless it is to be the same.
  await put(ws, { "look.reading_font": "interface" });
  await expect.poll(async () => (await look(said)).font).toBe("IBM Plex Sans");
});

test("fonts_of_the_mac: any font of this Mac can be found and chosen", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.open("settings", "appearance");
  const { page } = ws;
  const reading = page.getByRole("button", { name: "Chat and plan font" });
  await expect(reading).toHaveAccessibleName(
    "Chat and plan font: Same as the interface",
  );
  const find = page.getByRole("combobox", { name: "Find a font" });
  const options = page.getByRole("option");
  await reading.click();
  await expect(find).toBeFocused();
  // Those of Goober are there at once. The first look at the Mac takes a while.
  await expect(options.first()).toHaveText(/^Same as the interface/);
  const ofMac = page.getByRole("group", { name: "On your Mac" });
  await expect(ofMac.getByRole("option").first()).toBeVisible({
    timeout: 60_000,
  });
  await page.keyboard.type("new roman times");
  await expect(options).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(find).toHaveCount(0);
  await expect(reading).toBeFocused();
  await expect(reading).toHaveText("Times New Roman");
  await expect
    .poll(() => stored(ws))
    .toMatchObject({ "look.reading_font": "mac:Times New Roman" });
  const drawnWith = () =>
    page
      .locator(".type-sample .text")
      .evaluate((it) => getComputedStyle(it).fontFamily);
  expect(await drawnWith()).toMatch(/^"Times New Roman", /);

  // Leaving the list changes nothing.
  await page.keyboard.press("ArrowDown");
  await expect(find).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Escape");
  await expect(find).toHaveCount(0);
  await expect(reading).toBeFocused();
  await expect(reading).toHaveText("Times New Roman");

  // A terminal gets only those whose letters are all as wide.
  const mono = page.getByRole("button", { name: "Code and terminal font" });
  await mono.click();
  await page.keyboard.type("courier new");
  await expect(options).toHaveCount(1);
  await find.fill("times");
  await expect(page.getByText("No font has this name.")).toBeVisible();
  await page.keyboard.press("Escape");

  // What isn't there any more is said, and the standard one is used.
  await put(ws, { "look.font": "mac:Nowhere Grotesk" });
  await expect(
    page.getByText("This font isn't on your Mac any more, so you see Figtree."),
  ).toBeVisible();
  // Another start knows it before it has asked for any font.
  await put(ws, { "look.font": "mac:Courier New" });
  await expect.poll(async () => (await drawn(page)).font).toBe("Courier New");
});

test("the slider for the size stays under the pointer while the text grows", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.open("settings", "appearance");
  const { page } = ws;
  await toSize(ws, 1440, 900);
  const slider = control(page, "look.size");
  await slider.scrollIntoViewIfNeeded();
  const start = await slider.boundingBox();
  if (start === null) throw new Error("the slider is not there");
  const y = start.y + start.height / 2;
  const at = (share: number) => start.x + 8 + share * (start.width - 16);
  const { min, max } = SETTINGS["look.size"];
  const all = max - min;
  await page.mouse.move(at(3 / all), y);
  await page.mouse.down();
  for (const step of [4, 6, 8, all]) {
    await page.mouse.move(at(step / all), y);
    await expect.poll(async () => (await drawn(page)).size).toBe(min + step);
    const now = await slider.boundingBox();
    expect(Math.abs((now?.x ?? 0) - start.x)).toBeLessThan(2);
    expect(Math.abs((now?.y ?? 0) - start.y)).toBeLessThan(2);
  }
  await page.mouse.up();
  await expect.poll(async () => (await stored(ws))["look.size"]).toBe(max);
});

// Layout --------------------------------------------------------------------------------

const PARTS = [
  ".top-bar",
  ".strip",
  ".sidebar",
  ".screen",
  ".status-bar",
] as const;
type Part = (typeof PARTS)[number];
interface Box {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

const boxes = (page: Page): Promise<Record<Part, Box>> =>
  page.evaluate(
    (parts) =>
      Object.fromEntries(
        parts.map((part) => {
          const box = document.querySelector(part)?.getBoundingClientRect();
          const { left, right, top, bottom } = box as DOMRect;
          return [part, { left, right, top, bottom }];
        }),
      ) as Record<Part, Box>,
    PARTS,
  );

const areApart = (a: Box, b: Box): boolean =>
  a.right <= b.left ||
  b.right <= a.left ||
  a.bottom <= b.top ||
  b.bottom <= a.top;

const STRIPS = ["left", "right", "top", "bottom"] as const;
const SIDES = ["left", "right"] as const;

/** The parts of the window in the order in which Tab goes through them. */
async function tabOrder(page: Page): Promise<string[]> {
  await page.evaluate(() => {
    const top = Object.assign(document.createElement("button"), { id: "top" });
    document.body.prepend(top);
    top.focus();
  });
  const order: string[] = [];
  for (let presses = 0; presses < 100; presses++) {
    await page.keyboard.press("Tab");
    const part = await page.evaluate((parts) => {
      const { activeElement } = document;
      if (activeElement === document.body || activeElement?.id === "top")
        return undefined;
      return parts.find((part) => activeElement?.closest(part)) ?? "elsewhere";
    }, PARTS);
    if (part === undefined) break;
    if (part !== order.at(-1)) order.push(part);
  }
  await page.evaluate(() => document.querySelector("#top")?.remove());
  return order;
}

test("layout_positions: the strip at each edge, the list on both sides, with and without names", async ({
  ws,
}) => {
  test.slow();
  const session = await waiting(ws);
  const { page } = ws;
  await ws.open("settings", "appearance");
  // Each can be chosen here, and is there at once.
  for (const strip of ["right", "top", "bottom", "left"] as const) {
    const name = strip.charAt(0).toUpperCase() + strip.slice(1);
    await pick(page, "look.strip", name);
    await expect.poll(async () => (await drawn(page)).strip).toBe(strip);
    // Or it could come after what another client asks for below.
    await expect.poll(async () => (await stored(ws))["look.strip"]).toBe(strip);
  }

  const GAP = 6;
  for (const [width, height] of [
    [1440, 900],
    [860, 600],
  ] as const) {
    await toSize(ws, width, height);
    for (const strip of STRIPS)
      for (const side of SIDES)
        for (const names of ["icons", "icons_and_names"] as const) {
          await put(ws, {
            "look.strip": strip,
            "look.session_side": side,
            "look.names": names,
          });
          await expect
            .poll(() => drawn(page))
            .toMatchObject({
              strip,
              sessionSide: side,
              names: names === "icons" ? "icons" : "names",
            });
          for (const screen of [["settings", "appearance"], session]) {
            await ws.open(...screen);
            const what = `${strip}, ${side}, ${names}, ${width}, ${screen[0]}`;
            const at = await boxes(page);
            const all = Object.values(at);
            for (const [index, one] of all.entries()) {
              for (const other of all.slice(index + 1))
                expect(areApart(one, other), what).toBe(true);
              expect(one.left, what).toBeGreaterThanOrEqual(0);
              expect(one.right, what).toBeLessThanOrEqual(width);
              expect(one.bottom, what).toBeLessThanOrEqual(height);
            }
            const { ".strip": bar, ".sidebar": list, ".screen": main } = at;
            const away = {
              left: bar.left,
              right: width - bar.right,
              top: bar.top - at[".top-bar"].bottom,
              bottom: at[".status-bar"].top - bar.bottom,
            }[strip];
            expect(away, what).toBeGreaterThanOrEqual(0);
            expect(away, what).toBeLessThanOrEqual(GAP);
            // It runs along its edge.
            const isWide = bar.right - bar.left > bar.bottom - bar.top;
            expect(isWide, what).toBe(strip === "top" || strip === "bottom");
            expect(list.left < main.left, what).toBe(side === "left");
            // And there is room for what it is all about.
            expect(main.right - main.left, what).toBeGreaterThan(380);
            const label = page.locator(".strip-name").first();
            const shown = (await label.boundingBox())?.width ?? 0;
            expect(shown > 1, what).toBe(names !== "icons");
          }
        }
  }
});

test("layout_positions: Tab goes through the window as it is seen", async ({
  ws,
}) => {
  test.slow();
  await ws.onboard();
  await ws.project();
  await ws.open("projects");
  const { page } = ws;
  await expect(page.locator(".today")).toBeVisible();
  for (const strip of STRIPS)
    for (const side of SIDES) {
      await put(ws, { "look.strip": strip, "look.session_side": side });
      await expect
        .poll(() => drawn(page))
        .toMatchObject({ strip, sessionSide: side });
      const work = [".sidebar", ".screen"];
      if (side === "right") work.reverse();
      const body =
        strip === "left" || strip === "top"
          ? [".strip", ...work]
          : [...work, ".strip"];
      expect(await tabOrder(page), `${strip}, ${side}`).toEqual([
        ".top-bar",
        ...body,
        ".status-bar",
      ]);
    }
  await ws.open("settings", "appearance");
  await expectReachable(page);
});

test("layout_positions: a narrow window says why the strip is not at a side", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.open("settings", "appearance");
  const { page } = ws;
  const why = page.getByText("This window is too narrow for the icon strip");
  await expect(why).toBeHidden();
  await toSize(ws, 480, 600);
  await expect(why).toBeVisible();
  const { ".strip": bar, ".screen": main } = await boxes(page);
  expect(bar.bottom).toBeLessThanOrEqual(main.top);
});

// The way back ----------------------------------------------------------------------------

test("reset_look: one click, no question, and Undo", async ({ ws }) => {
  await ws.onboard();
  await put(ws, UNREADABLE);
  await ws.open("settings", "appearance");
  const { page } = ws;
  await expect.poll(() => drawn(page)).toMatchObject(LOOKS_UNREADABLE);
  await backButton(page).click();
  await expect.poll(() => drawn(page)).toEqual(LOOKS_STANDARD);
  await expect(page.locator("dialog[open]")).toHaveCount(0);
  await expect.poll(() => stored(ws)).toEqual(STANDARD);
  await expect(toast(page)).toContainText("The standard look is back.");

  await toast(page).getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => drawn(page)).toMatchObject(LOOKS_UNREADABLE);
  await expect.poll(() => stored(ws)).toEqual(UNREADABLE);

  // What was chosen after it stays when it is undone, and that is said.
  await backButton(page).click();
  await expect.poll(() => stored(ws)).toEqual(STANDARD);
  await pick(page, "look.palette", "Plum");
  await expect
    .poll(async () => (await stored(ws))["look.palette"])
    .toBe("plum");
  await toast(page).getByRole("button", { name: "Undo" }).click();
  await expect(toast(page)).toContainText(
    "What you changed since then stays. The rest is back as it was.",
  );
  await expect
    .poll(() => stored(ws))
    .toEqual({ ...UNREADABLE, "look.palette": "plum" });
});

test("reset_look: the keys work from every screen, also while the user writes", async ({
  ws,
}) => {
  const session = addressOf((await ws.talk()).session);
  const { page } = ws;
  const keys = "Alt+Meta+Digit0";
  for (const screen of [
    session,
    ["home"],
    ["projects"],
    ["terminals"],
    ["agents"],
    ["settings", "limits"],
  ]) {
    await put(ws, UNREADABLE);
    await expect.poll(() => drawn(page)).toMatchObject(LOOKS_UNREADABLE);
    await ws.open(...screen);
    if (screen === session) await page.locator("textarea").fill("Half a ");
    await page.keyboard.press(keys);
    await expect.poll(() => drawn(page), `${screen}`).toEqual(LOOKS_STANDARD);
    if (screen === session)
      await expect(page.locator("textarea")).toHaveValue("Half a ");
    await expect.poll(() => stored(ws)).toEqual(STANDARD);
  }

  // From a colour that is hidden by it, the keyboard goes to the palettes.
  await put(ws, UNREADABLE);
  await expect.poll(() => drawn(page)).toMatchObject(LOOKS_UNREADABLE);
  await ws.open("settings", "appearance");
  await control(page, "look.own_track").focus();
  await page.keyboard.press(keys);
  await expect.poll(() => drawn(page)).toEqual(LOOKS_STANDARD);
  await expect(page.getByRole("radio", { name: "Charcoal" })).toBeFocused();
});

test("reset_look: the menu of the Mac leads back too", async ({ ws }) => {
  await ws.onboard();
  await put(ws, UNREADABLE);
  const { page } = ws;
  await expect.poll(() => drawn(page)).toMatchObject(LOOKS_UNREADABLE);
  const label = await ws.goober.app.evaluate(({ Menu }) => {
    const item = Menu.getApplicationMenu()?.getMenuItemById("standard-look");
    item?.click();
    return item?.label;
  });
  expect(label).toBe("Back to the standard look");
  await expect.poll(() => drawn(page)).toEqual(LOOKS_STANDARD);
  await expect.poll(() => stored(ws)).toEqual(STANDARD);
});

test("a message covers nothing that the user goes on with", async ({ ws }) => {
  const session = addressOf((await ws.talk()).session);
  const { page } = ws;
  for (const [strip, width] of [
    ["left", 1440],
    ["bottom", 860],
  ] as const) {
    await toSize(ws, width, 900);
    for (const [screen, part] of [
      [session, ".composer"],
      [["settings", "appearance"], ".screen .note >> nth=-1"],
    ] as const) {
      await put(ws, { ...STANDARD, "look.strip": strip });
      await ws.open(...screen);
      await page.keyboard.press("Alt+Meta+Digit0");
      await expect(toast(page)).toBeVisible();
      // The strip has gone back to the left. It comes back for the measure.
      await put(ws, { ...STANDARD, "look.strip": strip });
      await expect
        .poll(() => page.evaluate(() => document.documentElement.dataset.strip))
        .toBe(strip);
      // At the end of a page that is longer than the window.
      await page
        .locator(".screen")
        .evaluate((screen) => screen.scrollTo(0, screen.scrollHeight));
      const message = await toast(page).boundingBox();
      const below = await page.locator(part).first().boundingBox();
      if (!message || !below) throw new Error("both are there");
      expect(message.y, `${strip}, ${part}`).toBeGreaterThanOrEqual(
        below.y + below.height - 1,
      );
    }
  }
});

test("reset_look: it shows at once when the engine doesn't answer, and is stored when it does", async ({
  ws,
}) => {
  await ws.onboard();
  await put(ws, UNREADABLE);
  const { page, goober } = ws;
  await expect.poll(() => drawn(page)).toMatchObject(LOOKS_UNREADABLE);
  const pid = (await goober.enginePid()) as number;
  process.kill(pid, "SIGSTOP");
  try {
    await page.keyboard.press("Alt+Meta+Digit0");
    await expect.poll(() => drawn(page)).toEqual(LOOKS_STANDARD);
  } finally {
    process.kill(pid, "SIGCONT");
  }
  await expect.poll(() => stored(ws)).toEqual(STANDARD);
  expect(await drawn(page)).toEqual(LOOKS_STANDARD);
});

test("look_stored_as_names: the engine and the note of the last look have names, and no palette", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.open("settings", "appearance");
  const { page } = ws;
  await pick(page, "look.palette", "High contrast");
  await control(page, "look.mono").click();
  await page.getByRole("option", { name: "Menlo" }).click();
  await pick(page, "look.names", "Icons and names");
  const chosen = {
    ...STANDARD,
    "look.palette": "high_contrast",
    "look.mono": "menlo",
    "look.names": "icons_and_names",
  };
  await expect.poll(() => stored(ws)).toEqual(chosen);
  const note = async () =>
    JSON.parse(
      await readFile(join(ws.goober.dir, "app/look.json"), "utf8").catch(
        () => "null",
      ),
    );
  await expect.poll(note).toEqual({
    settings: chosen,
    own: null,
    ground: PALETTES.high_contrast.colors.ground,
  });
});

// Around it ---------------------------------------------------------------------------------

test("the next start begins in the last look, with an engine and without one", async ({
  ws,
}) => {
  await ws.onboard();
  const look = {
    "look.palette": "paper",
    "look.size": 17,
    "look.strip": "top",
  } satisfies Look;
  await put(ws, look);
  const { goober } = ws;
  const looks = { palette: "paper", size: 17, strip: "top" };
  await expect.poll(() => drawn(ws.page)).toMatchObject(looks);

  // Whatever the page is drawn with from its first moment on.
  await ws.page.addInitScript(() => {
    const were: string[] = [];
    Object.assign(window, { were });
    new MutationObserver(() => {
      const root = document.documentElement;
      // Until there is a colour there is nothing to be seen.
      if (!root?.style.getPropertyValue("--color-ground")) return;
      const scale = root.style.getPropertyValue("--text-scale");
      const now = [root.dataset.palette, scale, root.dataset.strip].join(" ");
      if (now !== were.at(-1)) were.push(now);
    }).observe(document, { attributes: true, childList: true, subtree: true });
  });
  await ws.page.reload();
  await goober.connected();
  await expect(ws.page.locator(".today")).toBeVisible();
  const were = await ws.page.evaluate(
    () => (window as unknown as { were: string[] }).were,
  );
  expect(were).toEqual([`paper ${17 / 14} top`]);

  await goober.close();
  await goober.stopEngine();
  const engine = await goober.program("exit 75");
  const page = await goober.launch({ engine });
  await expect.poll(() => drawn(page)).toMatchObject(looks);
  const behind = await goober.app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()[0]?.getBackgroundColor(),
  );
  expect(behind?.toLowerCase()).toBe(PALETTES.paper.colors.ground);
  // The way back does not need an engine either.
  await page.keyboard.press("Alt+Meta+Digit0");
  await expect.poll(() => drawn(page)).toEqual(LOOKS_STANDARD);
  await expect(toast(page)).toContainText("couldn't store it yet");
});

test("follow_reduced_motion: nothing moves when the Mac says so, and there is no setting", async ({
  ws,
}) => {
  const session = await waiting(ws);
  const { page } = ws;
  await ws.open(...session);
  const moving = () =>
    page.evaluate(
      () =>
        [...document.querySelectorAll("*")].filter((element) => {
          const style = getComputedStyle(element);
          const takesTime = style.transitionDuration
            .split(",")
            .some((time) => Number.parseFloat(time) > 0);
          return takesTime || style.animationName !== "none";
        }).length,
    );
  await page.emulateMedia({ reducedMotion: "no-preference" });
  expect(await moving()).toBeGreaterThan(0);
  // While it is open.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(moving).toBe(0);
  await ws.open("settings", "appearance");
  expect(await moving()).toBe(0);
  await expect(page.getByText("When Reduce motion is on")).toBeVisible();
  // There is one for the picture on the home screen, which can only stop it.
  expect(KEYS.filter((key) => /motion|anim/.test(key))).toEqual([
    "look.home_animate",
  ]);
});

for (const palette of NAMES)
  test(`look_a11y: nothing serious on any screen in ${PALETTE_NAMES[palette]}`, async ({
    ws,
  }) => {
    test.slow();
    const session = await waiting(ws);
    await put(ws, { "look.palette": palette });
    const { page } = ws;
    await expect.poll(() => paletteOf(page)).toBe(palette);
    for (const screen of [
      ["settings", "appearance"],
      ["settings", "keys"],
      ["settings", "tools"],
      session,
      ["home"],
      ["projects"],
      ["terminals"],
      ["agents"],
    ]) {
      await ws.open(...screen);
      expect(await violations(page), `${screen}`).toEqual([]);
    }
  });
