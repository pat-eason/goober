// The settings of how Goober looks. The whole app is the preview: every choice
// shows everywhere at once, and there is nothing to save.

import { SETTINGS } from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { pictureFor, SCENES, type SceneChoice } from "../home/day.ts";
import { Still } from "../home/sheet.tsx";
import {
  Button,
  Field,
  Section as Part,
  Problem,
  useAction,
  useSaving,
} from "../settings/parts/parts.tsx";
import { Toggle, UNCHANGED } from "../settings/parts/saved.tsx";
import type { Control, Section } from "../settings/section.ts";
import { WaitingDot } from "../shell/icons.tsx";
import {
  CODE_FONTS,
  type Families,
  familyOf,
  INTERFACE_FONTS,
  nameOnMac,
  READING_FONTS,
} from "../shell/tokens/fonts.ts";
import { fontsOfMac, isOnMac } from "../shell/tokens/mac-fonts.ts";
import "./appearance.css";
import { backToStandard, choose, tryOwn } from "./change.ts";
import { FontPicker } from "./font-picker.tsx";
import { type Look, type OwnKey, useLook, useOwnCheck } from "./look.tsx";
import { inPalette, Sample, Track } from "./sample.tsx";
import {
  ownPalette,
  PALETTE_NAMES,
  PALETTES,
  type PaletteName,
} from "./tokens/palettes.ts";
import { hardToRead } from "./words.ts";

/** Not a setting of the engine. It puts all of the others back. */
const STANDARD_LOOK = "look.standard";

function Appearance({ rest }: { rest: readonly string[] }) {
  const look = useLook();
  return (
    <>
      <Sample />
      <Part title="Colors">
        <Colors look={look} wanted={rest[0]} />
        <p className="note">
          Every palette keeps one color for "waiting on you" and uses it for
          nothing else.
        </p>
      </Part>
      <Part title="Text">
        <Text look={look} />
      </Part>
      <Part title="Layout">
        <div className="pairs">
          {LAYOUT.map((row) => (
            <Segments key={row.id} {...row} look={look} />
          ))}
          <Size {...SIDEBAR} look={look} />
        </div>
        <p className="note when-narrow">
          This window is too narrow for the icon strip at a side, or for the
          session list. Both show as chosen here once the window is wider.
        </p>
      </Part>
      <Part title="Tabs">
        <WaitingStill look={look} />
      </Part>
      <Part title="Home picture">
        <Scenes look={look} />
        <Animated look={look} />
      </Part>
      <Standard />
    </>
  );
}

// Colours ------------------------------------------------------------------------------

const PALETTE_ORDER = Object.keys(PALETTE_NAMES) as PaletteName[];

function Colors({
  look,
  wanted,
}: {
  look: Look;
  /** The setting that the address names, or the one that was searched for. */
  wanted?: string | undefined;
}) {
  const { problem, run } = useSaving(UNCHANGED);
  const check = useOwnCheck(look, true);
  const chosen = look["look.palette"];
  const name = useId();
  const pick = (palette: PaletteName) =>
    void run(() => choose("look.palette", palette));
  const own = check && ownPalette(check.colors);
  return (
    <>
      <fieldset className="plain palettes" data-setting-id="look.palette">
        <legend className="unseen">Colors</legend>
        {PALETTE_ORDER.map((each) => {
          const palette = each === "own" ? own : PALETTES[each];
          return (
            <label key={each} className="palette">
              <input
                type="radio"
                name={name}
                checked={each === chosen}
                onChange={() => pick(each)}
              />
              <span
                className="palette-sample"
                style={palette && inPalette(palette)}
                aria-hidden="true"
              >
                <Track>
                  <WaitingDot />
                </Track>
              </span>
              {PALETTE_NAMES[each]}
            </label>
          );
        })}
      </fieldset>
      {problem !== undefined && <Problem>{problem}</Problem>}
      <Own
        look={look}
        // Search can lead to a colour of a palette that is not in use.
        shown={chosen === "own" || wanted?.startsWith("look.own_") === true}
        problems={check && hardToRead(check)}
      />
    </>
  );
}

const OWN: { id: OwnKey; label: string }[] = [
  { id: "look.own_base", label: "Background" },
  { id: "look.own_track", label: "Tracks" },
];

function Own({
  look,
  shown,
  problems,
}: {
  look: Look;
  shown: boolean;
  /** Undefined while the engine has not said yet. */
  problems: readonly string[] | undefined;
}) {
  const { problem, run } = useSaving(UNCHANGED);
  const store = (id: OwnKey, color: string) =>
    tryOwn(id, color, (color) =>
      run(async () => {
        await choose(id, color);
        if (look["look.palette"] !== "own") await choose("look.palette", "own");
      }),
    );
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    // The keys for the standard look work here too. What had the keyboard is
    // hidden then, so it goes to the palette that is chosen now.
    if (!shown && box.current?.contains(document.activeElement))
      box.current.parentElement
        ?.querySelector<HTMLElement>(".palettes :checked")
        ?.focus();
  }, [shown]);
  return (
    <div ref={box} className="own-colors" hidden={!shown}>
      {OWN.map(({ id, label }) => (
        <label key={id} className="own-color">
          {label}
          <input
            type="color"
            data-setting-id={id}
            value={look[id]}
            onChange={({ target }) => store(id, target.value)}
          />
        </label>
      ))}
      <div className="own-says" role="status">
        {problems?.length === 0 && (
          <p className="soft">Everything is easy to read.</p>
        )}
        {problems?.map((sentence) => (
          <p key={sentence}>{sentence}</p>
        ))}
        {problems !== undefined && problems.length > 0 && (
          <p className="soft">
            All the other palettes are easy to read. Your two colors are kept
            when you choose one.
          </p>
        )}
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

// Text ----------------------------------------------------------------------------------

interface FontRow {
  id: "look.font" | "look.reading_font" | "look.mono";
  label: string;
  families: Families;
}

const FONT: FontRow = {
  id: "look.font",
  label: "Interface font",
  families: INTERFACE_FONTS,
};
const READING_FONT: FontRow = {
  id: "look.reading_font",
  label: "Chat and plan font",
  families: READING_FONTS,
};
const CODE_FONT: FontRow = {
  id: "look.mono",
  label: "Code and terminal font",
  families: CODE_FONTS,
};

/** What is on the page above it, when that says a part of its name. */
interface Short {
  short?: string | undefined;
}

function FontChoice({
  id,
  label,
  short,
  families,
  look,
}: FontRow & Short & { look: Look }) {
  const { problem, run } = useSaving(UNCHANGED);
  return (
    <Field
      label={short ?? label}
      problem={problem}
      note={missing(families, look[id])}
    >
      {(wiring) => (
        <FontPicker
          {...wiring}
          aria-label={label}
          data-setting-id={id}
          isCode={id === "look.mono"}
          families={families}
          chosen={look[id]}
          onChoose={(font) =>
            void run(() => choose(id, font as Look[typeof id]))
          }
        />
      )}
    </Field>
  );
}

/** The user has to know why it looks different from what they chose. */
function missing(families: Families, id: string): string | undefined {
  const name = nameOnMac(id);
  const { name: instead } = families[0];
  if (name === undefined)
    return familyOf(families, id).id === id
      ? undefined
      : `The font that was chosen isn't in this version of Goober, so this is ${instead}.`;
  return isOnMac(name)
    ? undefined
    : `This font isn't on your Mac any more, so you see ${instead}.`;
}

interface SizeRow {
  id:
    | "look.size"
    | "look.reading_size"
    | "look.mono_size"
    | "look.sidebar_width";
  label: string;
}

const SIZE: SizeRow = { id: "look.size", label: "Interface size" };
const READING_SIZE: SizeRow = {
  id: "look.reading_size",
  label: "Chat and plan size",
};
const CODE_SIZE: SizeRow = {
  id: "look.mono_size",
  label: "Code and terminal size",
};

const SIDEBAR: SizeRow = { id: "look.sidebar_width", label: "Sidebar width" };

function Size({ id, label, short, look }: SizeRow & Short & { look: Look }) {
  const { problem, run } = useSaving(UNCHANGED);
  const { min, max } = SETTINGS[id];
  const size = look[id];
  return (
    <div className="size">
      <Field label={short ?? label} problem={problem}>
        {(wiring) => (
          <input
            {...wiring}
            type="range"
            data-setting-id={id}
            aria-label={label}
            min={min}
            max={max}
            value={size}
            aria-valuetext={`${size} pixels`}
            onChange={({ target }) =>
              void run(() => choose(id, target.valueAsNumber))
            }
          />
        )}
      </Field>
      {/* The slider says it too. */}
      <span className="size-now" aria-hidden="true">
        {size} px
      </span>
    </div>
  );
}

const LINES = [
  ["tight", "Tight"],
  ["normal", "Normal"],
  ["loose", "Loose"],
] as const;

const READING_LINES = {
  id: "look.reading_lines",
  label: "Chat and plan line spacing",
  options: LINES,
} as const;
const CODE_LINES = {
  id: "look.mono_lines",
  label: "Code and terminal line spacing",
  options: LINES,
} as const;

/** What text is for, with everything about it in one row. */
function Type({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="plain type">
      <legend className="type-title">{title}</legend>
      <div className="type-row">{children}</div>
    </fieldset>
  );
}

function Text({ look }: { look: Look }) {
  // It takes some seconds the first time, so it begins before a list is open.
  // Without a click just before, the browser refuses. Then the list asks.
  useEffect(() => void fontsOfMac().catch(() => {}), []);
  return (
    <>
      <Type title="Interface">
        <FontChoice {...FONT} short="Font" look={look} />
        <Size {...SIZE} short="Size" look={look} />
      </Type>
      <Type title="Chats and plans">
        <FontChoice {...READING_FONT} short="Font" look={look} />
        <Size {...READING_SIZE} short="Size" look={look} />
        <Segments {...READING_LINES} short="Line spacing" look={look} />
      </Type>
      <Type title="Code and terminals">
        <FontChoice {...CODE_FONT} short="Font" look={look} />
        <Size {...CODE_SIZE} short="Size" look={look} />
        <Segments {...CODE_LINES} short="Line spacing" look={look} />
      </Type>
      <TypeSample />
    </>
  );
}

/** Letters that are easily taken for others, in the places where they matter. */
const TypeSample = () => (
  <div
    className="type-sample"
    role="img"
    aria-label="Some lines of a chat and of code as they look now"
  >
    <div className="text">
      <p>
        Retries wait 2, 4 and 8 seconds. After the third one the event goes to{" "}
        <code className="code">dead_letters</code>, where somebody can look at
        it and send it again.
      </p>
    </div>
    <pre className="type-code">
      {"const wait = 2 ** attempt * 1_000; // 0O 1lI\n$ pnpm test retries"}
    </pre>
  </div>
);

// Layout --------------------------------------------------------------------------------

type LayoutKey =
  "look.strip" | "look.names" | "look.session_side" | "look.space";
type SegmentKey = LayoutKey | "look.reading_lines" | "look.mono_lines";

interface SegmentRow<K extends SegmentKey = SegmentKey> {
  id: K;
  label: string;
  options: readonly (readonly [value: string, name: string])[];
}

const LAYOUT: SegmentRow<LayoutKey>[] = [
  {
    id: "look.strip",
    label: "Icon strip",
    options: [
      ["left", "Left"],
      ["right", "Right"],
      ["top", "Top"],
      ["bottom", "Bottom"],
    ],
  },
  {
    id: "look.names",
    label: "Icon strip shows",
    options: [
      ["icons", "Icons"],
      ["icons_and_names", "Icons and names"],
    ],
  },
  {
    id: "look.session_side",
    label: "Session list",
    options: [
      ["left", "Left"],
      ["right", "Right"],
    ],
  },
  {
    id: "look.space",
    label: "Spacing",
    options: [
      ["compact", "Compact"],
      ["roomy", "Roomy"],
    ],
  },
];

/** One of a few, next to each other. */
function Segments({
  id,
  label,
  short,
  options,
  look,
}: SegmentRow & Short & { look: Look }) {
  const { problem, run } = useSaving(UNCHANGED);
  const name = useId();
  return (
    <fieldset className="plain" data-setting-id={id} aria-label={label}>
      <legend className="label">{short ?? label}</legend>
      <div className="modes">
        {options.map(([value, words]) => (
          <label key={value}>
            <input
              type="radio"
              name={name}
              checked={look[id] === value}
              onChange={() =>
                void run(() => choose(id, value as Look[SegmentKey]))
              }
            />
            {words}
          </label>
        ))}
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </fieldset>
  );
}

// Tabs ----------------------------------------------------------------------------------

function WaitingStill({ look }: { look: Look }) {
  return (
    <Toggle
      name="Keep waiting tabs still"
      note="A tab that waits for you has a ring that pulses. With this on the ring stays, and it doesn't move."
      on={look["look.waiting_still"]}
      save={keepStill}
      data-setting-id="look.waiting_still"
    />
  );
}

const keepStill = (on: boolean) => choose("look.waiting_still", on);

// The home picture ------------------------------------------------------------------------

const SCENE_NAMES: readonly (readonly [SceneChoice, name: string])[] = [
  ["rotate", "A new one each day"],
  ["valley", "Valley"],
  ["coast", "Coast"],
  ["lake", "Lake"],
  ["none", "No picture"],
];

function Scenes({ look }: { look: Look }) {
  const { problem, run } = useSaving(UNCHANGED);
  const name = useId();
  // As they are at this time of day.
  const [now] = useState(() => new Date());
  const chosen = look["look.home_scene"];
  return (
    <>
      <fieldset
        className="plain palettes scenes"
        data-setting-id="look.home_scene"
      >
        <legend className="unseen">Home picture</legend>
        {SCENE_NAMES.map(([scene, words]) => (
          <label key={scene} className="palette">
            <input
              type="radio"
              name={name}
              checked={scene === chosen}
              onChange={() => void run(() => choose("look.home_scene", scene))}
            />
            <span className="scene-sample" aria-hidden="true">
              {(scene === "rotate" ? SCENES : [scene]).map((each) => {
                const picture = pictureFor(now, each);
                return picture ? (
                  <Still key={each} picture={picture} />
                ) : (
                  <span key={each} className="scene-none" />
                );
              })}
            </span>
            {words}
          </label>
        ))}
      </fieldset>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}

function Animated({ look }: { look: Look }) {
  const none = look["look.home_scene"] === "none";
  return (
    <Toggle
      name="Animate the home picture"
      note={
        none
          ? "There is no picture to animate."
          : "It rests while you use another app."
      }
      on={look["look.home_animate"]}
      save={animateHome}
      disabled={none}
      data-setting-id="look.home_animate"
    />
  );
}

const animateHome = (on: boolean) => choose("look.home_animate", on);

// The way back ----------------------------------------------------------------------------

function Standard() {
  const { busy, run } = useAction();
  return (
    <div className="stack">
      <p className="note">
        When Reduce motion is on in the settings of your Mac, nothing in Goober
        moves.
      </p>
      <div className="standard">
        <Button
          data-setting-id={STANDARD_LOOK}
          busy={busy}
          onClick={() => void run(backToStandard)}
        >
          Back to the standard look
        </Button>
        <p className="note">
          <kbd>Option</kbd> <kbd>Command</kbd> <kbd>0</kbd> does the same from
          every screen, and so does the View menu.
        </p>
      </div>
    </div>
  );
}

// For the list of all settings -------------------------------------------------------------

/** One control by itself, as it is on the page. */
const here = (draw: (look: Look) => ReactNode) => <WithLook draw={draw} />;

const WithLook = ({ draw }: { draw: (look: Look) => ReactNode }) =>
  draw(useLook());

const segments = (id: LayoutKey) =>
  here((look) =>
    LAYOUT.filter((row) => row.id === id).map((row) => (
      <Segments key={id} {...row} look={look} />
    )),
  );

const ownColor = (id: OwnKey) =>
  here((look) => <Colors look={look} wanted={id} />);

const CONTROLS: readonly Control[] = [
  {
    id: "look.palette",
    itself: here((look) => <Colors look={look} />),
    label: "Colors",
    synonyms: [
      "dark mode",
      "light mode",
      "theme",
      "palette",
      "contrast",
      ...Object.values(PALETTE_NAMES).map((name) => name.toLowerCase()),
    ],
    kind: "choice",
  },
  {
    id: "look.own_base",
    itself: ownColor("look.own_base"),
    label: "Your own background color",
    synonyms: ["custom color", "backdrop"],
    kind: "color",
  },
  {
    id: "look.own_track",
    itself: ownColor("look.own_track"),
    label: "Your own track color",
    synonyms: ["accent color", "highlight", "lines"],
    kind: "color",
  },
  {
    id: "look.font",
    itself: here((look) => <FontChoice {...FONT} look={look} />),
    label: "Interface font",
    synonyms: ["typeface", "typography", "lettering", "easier to read"],
    kind: "choice",
  },
  {
    id: "look.reading_font",
    itself: here((look) => <FontChoice {...READING_FONT} look={look} />),
    label: "Chat and plan font",
    synonyms: ["typeface", "typography", "message font", "serif"],
    kind: "choice",
  },
  {
    id: "look.mono",
    itself: here((look) => <FontChoice {...CODE_FONT} look={look} />),
    label: "Code and terminal font",
    synonyms: ["monospace", "typeface", "typography"],
    kind: "choice",
  },
  {
    id: "look.size",
    itself: here((look) => <Size {...SIZE} look={look} />),
    label: "Interface size",
    synonyms: ["bigger text", "smaller text", "larger", "zoom", "text size"],
    kind: "number",
  },
  {
    id: "look.reading_size",
    itself: here((look) => <Size {...READING_SIZE} look={look} />),
    label: "Chat and plan size",
    synonyms: ["bigger messages", "smaller messages", "larger chat"],
    kind: "number",
  },
  {
    id: "look.reading_lines",
    itself: here((look) => <Segments {...READING_LINES} look={look} />),
    label: "Chat and plan line spacing",
    synonyms: ["line height", "leading", "typography", "dense", "airy"],
    kind: "choice",
  },
  {
    id: "look.mono_size",
    itself: here((look) => <Size {...CODE_SIZE} look={look} />),
    label: "Code and terminal size",
    synonyms: ["bigger code", "smaller code", "larger terminal"],
    kind: "number",
  },
  {
    id: "look.mono_lines",
    itself: here((look) => <Segments {...CODE_LINES} look={look} />),
    label: "Code and terminal line spacing",
    synonyms: ["line height", "leading", "typography"],
    kind: "choice",
  },
  {
    id: "look.strip",
    itself: segments("look.strip"),
    label: "Icon strip",
    synonyms: ["navigation", "toolbar", "left", "right", "top", "bottom"],
    kind: "choice",
  },
  {
    id: "look.names",
    itself: segments("look.names"),
    label: "Icon strip shows",
    synonyms: ["icons and names", "labels", "words beside icons"],
    kind: "choice",
  },
  {
    id: "look.session_side",
    itself: segments("look.session_side"),
    label: "Session list",
    synonyms: ["sidebar", "side", "swap sides"],
    kind: "choice",
  },
  {
    id: "look.sidebar_width",
    itself: here((look) => <Size {...SIDEBAR} look={look} />),
    label: "Sidebar width",
    synonyms: ["wider sidebar", "narrower sidebar", "long names", "cut names"],
    kind: "number",
  },
  {
    id: "look.space",
    itself: segments("look.space"),
    label: "Spacing",
    synonyms: ["compact", "roomy", "density", "padding"],
    kind: "choice",
  },
  {
    id: "look.home_scene",
    itself: here((look) => <Scenes look={look} />),
    label: "Home picture",
    synonyms: [
      "banner",
      "scene",
      "wallpaper",
      ...SCENE_NAMES.map(([, name]) => name.toLowerCase()),
    ],
    kind: "choice",
  },
  {
    id: "look.home_animate",
    itself: here((look) => <Animated look={look} />),
    label: "Animate the home picture",
    synonyms: ["banner", "animation", "motion", "movement"],
    kind: "switch",
    apply: animateHome,
  },
  {
    id: "look.waiting_still",
    itself: here((look) => <WaitingStill look={look} />),
    label: "Keep waiting tabs still",
    synonyms: ["pulse", "blinking", "flashing", "ring", "animation", "motion"],
    kind: "switch",
    apply: keepStill,
  },
  {
    id: STANDARD_LOOK,
    label: "Back to the standard look",
    synonyms: ["reset", "default look", "undo colors", "can't read"],
    kind: "action",
    apply: backToStandard,
  },
];

export const appearance: Section = {
  id: "appearance",
  label: "Appearance",
  title: "Appearance",
  lead: "Changes show right away.",
  controls: CONTROLS,
  Component: Appearance,
};
