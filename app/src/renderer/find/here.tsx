// The field that looks for a text in what is on display, at the upper edge of it. It
// takes no room there, so nothing moves when it comes or goes.
//
//   <FindHere finder={finder} />   just before what it looks through

import {
  type KeyboardEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { flushSync } from "react-dom";
import { DownIcon, Icon } from "../shell/icons.tsx";
import { shortcutOf, signsOf } from "../workarea/keys.ts";
import type { Finder } from "./finder.ts";
import { register } from "./places.ts";
import { countOf, FIND_HERE, reasonOf } from "./words.ts";
import "./find.css";

const LONGEST = 200;

export function FindHere({ finder }: { finder: Finder }) {
  const place = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const [isOpen, setOpen] = useState(false);
  const [text, setText] = useState("");
  const found = useSyncExternalStore(finder.watch, finder.found, finder.found);

  /** What had the keyboard before. */
  const last = useRef<Element>(null);
  const now = useRef({ isOpen, text });
  now.current = { isOpen, text };
  const open = useCallback(() => {
    const selected = finder.selected().trim();
    const isOne = selected !== "" && !selected.includes("\n");
    const next = isOne ? selected.slice(0, LONGEST) : now.current.text;
    const { activeElement } = document;
    if (activeElement !== field.current) last.current = activeElement;
    // At once, so that what is typed right after the key is in it.
    flushSync(() => {
      setText(next);
      setOpen(true);
    });
    field.current?.focus();
    field.current?.select();
    finder.go(next, 0);
  }, [finder]);
  const step = useCallback(
    (by: 1 | -1) => {
      const { isOpen, text } = now.current;
      if (isOpen && text !== "") finder.go(text, by);
      else open();
    },
    [finder, open],
  );
  useEffect(() => {
    if (!place.current) return;
    return register({
      element: place.current,
      open,
      step: (by) => step(by === 1 ? finder.way : (-finder.way as 1 | -1)),
    });
  }, [finder, open, step]);
  useEffect(() => () => finder.end(), [finder]);

  const close = () => {
    setOpen(false);
    finder.end();
    const it = last.current;
    const isThere = it instanceof HTMLElement && it !== document.body;
    if (isThere && it.checkVisibility()) it.focus({ preventScroll: true });
    else finder.focus();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const { key, shiftKey, metaKey, nativeEvent } = event;
    // The key belongs to whoever is still putting a character together.
    if (nativeEvent.isComposing || metaKey) return;
    if (key === "Escape") close();
    else if (key === "Enter")
      step(shiftKey ? (-finder.way as 1 | -1) : finder.way);
    else if (key === "ArrowUp") step(-1);
    else if (key === "ArrowDown") step(1);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const isNone = found === undefined || found.count === 0;
  return (
    <div className="find-here" ref={place}>
      {isOpen && (
        <search className="find-box" aria-label={FIND_HERE.name}>
          <input
            ref={field}
            type="text"
            value={text}
            maxLength={LONGEST}
            placeholder={FIND_HERE.name}
            aria-label={FIND_HERE.name}
            aria-keyshortcuts={shortcutOf("find")}
            spellCheck={false}
            autoComplete="off"
            onChange={({ target: { value } }) => {
              setText(value);
              finder.go(value, 0);
            }}
            onKeyDown={onKeyDown}
          />
          <span
            className="find-count"
            role="status"
            title={found && reasonOf(found)}
          >
            {text !== "" && found && countOf(found)}
          </span>
          <StepButton by={-1} isOff={isNone} way={finder.way} step={step} />
          <StepButton by={1} isOff={isNone} way={finder.way} step={step} />
          <button
            type="button"
            aria-label={FIND_HERE.close}
            title={`${FIND_HERE.close} (Esc)`}
            onClick={close}
          >
            <CloseIcon />
          </button>
        </search>
      )}
    </div>
  );
}

function StepButton({
  by,
  way,
  isOff,
  step,
}: {
  by: 1 | -1;
  way: 1 | -1;
  isOff: boolean;
  step: (by: 1 | -1) => void;
}) {
  const name = by === 1 ? FIND_HERE.down : FIND_HERE.up;
  const key = signsOf(by === way ? "find_next" : "find_before");
  return (
    <button
      type="button"
      data-up={by === -1 || undefined}
      aria-label={name}
      title={`${name} ${key}`}
      // It keeps the keyboard, which a button that is off would lose.
      aria-disabled={isOff}
      onClick={() => !isOff && step(by)}
    >
      <DownIcon />
    </button>
  );
}

const CloseIcon = () => (
  <Icon>
    <path d="M4.500 4.500l7 7M11.500 4.500l-7 7" />
  </Icon>
);
