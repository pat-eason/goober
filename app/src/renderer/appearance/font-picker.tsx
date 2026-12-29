// Choosing a typeface: those that Goober brings along, and those of this Mac.
// Each shows some letters of its own. The names stay in the font of the app, so
// that they can be read whatever they are the names of.

import {
  type CSSProperties,
  type KeyboardEvent,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { DownIcon } from "../shell/icons.tsx";
import {
  type Families,
  type Family,
  type FontId,
  familyOf,
  macFont,
} from "../shell/tokens/fonts.ts";
import { evenFontsOfMac, fontsOfMac } from "../shell/tokens/mac-fonts.ts";
import { type Anchor, anchorOf, hide, Popover } from "../workarea/menu.tsx";
import { matching } from "./fonts-found.ts";

/** What somebody looks at to tell typefaces apart. */
const LETTERS = "Ag 123";
const CODE_LETTERS = "0O 1l {}";

/** For appearance.css, which draws them. */
const lettersOf = ({ stack }: Family) =>
  ({ "--letters": stack }) as CSSProperties;

interface Props {
  /** For code and terminals, where all letters have to be as wide. */
  isCode: boolean;
  families: Families;
  chosen: string;
  onChoose: (font: FontId) => void;
}

export function FontPicker({
  isCode,
  families,
  chosen,
  onChoose,
  ...button
}: Props & {
  id: string;
  "aria-label": string;
  "data-setting-id": string;
  "aria-describedby"?: string;
  "aria-invalid"?: boolean;
}) {
  const [at, setAt] = useState<Anchor>();
  const it = useRef<HTMLButtonElement>(null);
  const used = familyOf(families, chosen);
  const name = button["aria-label"];
  return (
    <>
      <button
        {...button}
        ref={it}
        type="button"
        className="input font-button"
        aria-label={`${name}: ${used.name}`}
        aria-haspopup="dialog"
        aria-expanded={at !== undefined}
        onClick={() => setAt(anchorOf(it.current))}
        onKeyDown={(event) => {
          // As a menu of macOS does.
          if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
          event.preventDefault();
          setAt(anchorOf(it.current));
        }}
      >
        <span style={lettersOf(used)}>{used.name}</span>
        <DownIcon />
      </button>
      {at !== undefined && (
        <Popover
          at={at}
          role="dialog"
          label={name}
          close={() => setAt(undefined)}
        >
          <Fonts
            isCode={isCode}
            families={families}
            chosen={used.id}
            onChoose={onChoose}
          />
        </Popover>
      )}
    </>
  );
}

function Fonts({ isCode, families, chosen, onChoose }: Props) {
  const list = useId();
  const [text, setText] = useState("");
  const [ofMac, setOfMac] = useState<readonly string[] | "refused">();
  useEffect(() => {
    let isOver = false;
    (isCode ? evenFontsOfMac() : fontsOfMac()).then(
      (names) => isOver || setOfMac(names),
      () => isOver || setOfMac("refused"),
    );
    return () => {
      isOver = true;
    };
  }, [isCode]);

  const known = new Set(families.map(({ name }) => name));
  const others = Array.isArray(ofMac)
    ? (ofMac as string[])
        // It is in the list above, with a file of its own.
        .filter((name) => !known.has(name))
        .map((name) => familyOf(families, macFont(name)))
    : [];
  const groups = [
    { title: "In Goober", fonts: matching(families, text) },
    { title: "On your Mac", fonts: matching(others, text) },
  ].filter(({ fonts }) => fonts.length > 0);
  const all = groups.flatMap(({ fonts }) => fonts);

  const [wanted, setWanted] = useState(chosen);
  // What was typed can have taken it out of the list.
  const front = all.find(({ id }) => id === wanted) ?? all[0];
  const field = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => field.current?.focus(), []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: another one is in front, or the list is another one.
  useEffect(() => {
    box.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [front?.id, text, ofMac]);

  const take = (font: Family, inside: Element) => {
    // The button has the keyboard again before the letters change.
    hide(inside);
    if (font.id !== chosen) onChoose(font.id as FontId);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing || front === undefined) return;
    const at = all.indexOf(front);
    const to = {
      ArrowDown: all[(at + 1) % all.length],
      ArrowUp: all.at(at - 1),
      PageDown: all[Math.min(at + 8, all.length - 1)],
      PageUp: all[Math.max(at - 8, 0)],
    }[event.key];
    if (to) setWanted(to.id);
    else if (event.key === "Enter") take(front, event.currentTarget);
    else return;
    event.preventDefault();
  };
  const optionId = (font: Family) => `${list}-${encodeURIComponent(font.id)}`;
  return (
    <div className="fonts">
      <input
        ref={field}
        className="input"
        type="text"
        role="combobox"
        aria-label="Find a font"
        placeholder="Find a font"
        aria-expanded="true"
        aria-controls={list}
        aria-activedescendant={front && optionId(front)}
        autoComplete="off"
        spellCheck={false}
        value={text}
        onChange={({ target }) => setText(target.value)}
        onKeyDown={onKeyDown}
      />
      <div
        ref={box}
        id={list}
        className="fonts-list"
        role="listbox"
        aria-label="Fonts"
        tabIndex={-1}
      >
        {groups.map(({ title, fonts }) => (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset can't be in a list of options.
          <div key={title} role="group" aria-label={title}>
            <div className="work-menu-title" aria-hidden="true">
              {title}
            </div>
            {fonts.map((font) => (
              // biome-ignore lint/a11y/useKeyWithClickEvents: the field has the keys.
              // biome-ignore lint/a11y/useFocusableInteractive: the same.
              <div
                key={font.id}
                id={optionId(font)}
                className="font-row"
                role="option"
                aria-selected={font === front}
                data-chosen={font.id === chosen || undefined}
                // Or the field would lose the keyboard.
                onPointerDown={(event) => event.preventDefault()}
                onPointerMove={({ movementX, movementY }) => {
                  if (movementX !== 0 || movementY !== 0) setWanted(font.id);
                }}
                onClick={({ currentTarget }) => take(font, currentTarget)}
              >
                <span className="font-name">{font.name}</span>
                {font.id === chosen && <span className="unseen">, chosen</span>}
                <span
                  className="font-letters"
                  style={lettersOf(font)}
                  aria-hidden="true"
                >
                  {isCode ? CODE_LETTERS : LETTERS}
                </span>
              </div>
            ))}
          </div>
        ))}
      </div>
      <p className="note" role="status">
        {all.length === 0 && ofMac !== undefined && "No font has this name."}
        {ofMac === undefined && "Looking at the fonts of your Mac."}
        {ofMac === "refused" &&
          "Goober couldn't get the fonts of your Mac. Close this list and open it again."}
        {isCode &&
          Array.isArray(ofMac) &&
          all.length > 0 &&
          "Only fonts whose letters are all equally wide. A terminal needs that."}
      </p>
    </div>
  );
}
