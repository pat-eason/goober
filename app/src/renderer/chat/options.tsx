// The list above the field while something in it can be chosen: whom to ask and which
// file to name after an `@`, and what a message begins with after a `/`. The keyboard
// stays in the field.

import {
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useEffect,
  useId,
  useLayoutEffect,
  useReducer,
  useRef,
  useState,
} from "react";

export interface Option {
  /** No other one in the list has it. */
  id: string;
  shown: ReactNode;
  /** Undefined for one that is only there to say why it can't be chosen. */
  choose: (() => void) | undefined;
}

export interface Offer {
  /** The mark and what is written behind it so far. With another one, the best is chosen again. */
  written: string;
  /** What the list is, for a screen reader. */
  label: string;
  groups: readonly { label?: string; all: readonly Option[] }[];
  /** The one that is chosen before the keys lead to another. Else the first. */
  best?: string | undefined;
  /** Below the list, or in its place when nothing fits. */
  help?: string | undefined;
}

/** Where the caret is, as long as the user writes there. */
export function useCaret(field: RefObject<HTMLTextAreaElement | null>) {
  const [at, setAt] = useState<number>();
  /** Where it goes once the text is there. */
  const wanted = useRef<number>(undefined);
  // The text can be the same as before, and nothing else would draw it again.
  const [, draw] = useReducer((times: number) => times + 1, 0);
  useLayoutEffect(() => {
    if (wanted.current === undefined) return;
    field.current?.setSelectionRange(wanted.current, wanted.current);
    setAt(wanted.current);
    wanted.current = undefined;
  });
  return {
    at,
    goTo: (to: number) => {
      wanted.current = to;
      field.current?.focus();
      draw();
    },
    leave: () => setAt(undefined),
    follow: () => {
      const { current } = field;
      const isAt = current?.selectionStart === current?.selectionEnd;
      setAt(isAt ? current?.selectionStart : undefined);
    },
  };
}

export function useOptions(
  offer: Offer | undefined,
  { follow, leave }: Pick<ReturnType<typeof useCaret>, "follow" | "leave">,
) {
  const id = useId();
  /** Which one the keys led to, among those that fit what was written then. */
  const [picked, setPicked] = useState<{ id: string; written: string }>();
  const options = offer?.groups.flatMap(({ all }) => all) ?? [];
  const placeOf = (id: string | undefined) =>
    options.findIndex((each) => each.id === id);
  const wanted =
    picked && picked.written === offer?.written ? placeOf(picked.id) : -1;
  const chosen = wanted < 0 ? Math.max(0, placeOf(offer?.best)) : wanted;
  const isOpen = options.length > 0;
  const { help } = offer ?? {};
  // The keys lead to those that there is no room for.
  useEffect(() => {
    if (isOpen)
      document
        .getElementById(`${id}-${chosen}`)
        ?.scrollIntoView({ block: "nearest" });
  }, [isOpen, chosen, id]);

  const step = (by: number) => {
    const next = options[(chosen + by + options.length) % options.length];
    if (next && offer) setPicked({ id: next.id, written: offer.written });
  };
  const choose = (option: Option | undefined) => {
    if (option?.choose === undefined) return;
    // It is written out now, and nothing of it is left to choose.
    setPicked(undefined);
    option.choose();
  };

  const drawn = (option: Option) => {
    const index = options.indexOf(option);
    return (
      // The keyboard is in the field, which names the one that is chosen.
      // biome-ignore lint/a11y/useKeyWithClickEvents: the field has the keys.
      // biome-ignore lint/a11y/useFocusableInteractive: the same.
      <div
        key={option.id}
        id={`${id}-${index}`}
        className="mention-option"
        role="option"
        aria-selected={index === chosen}
        aria-disabled={option.choose === undefined || undefined}
        onClick={() => choose(option)}
      >
        {option.shown}
      </div>
    );
  };

  return {
    /** True when the key was for the list. */
    keyDown: (event: KeyboardEvent): boolean => {
      const { key, shiftKey, ctrlKey } = event;
      const isShown = isOpen || help !== undefined;
      if (!isOpen && !(isShown && key === "Escape")) return false;
      // With Control it leads to the next session.
      const takes = key === "Enter" || (key === "Tab" && !ctrlKey);
      if (key === "ArrowDown") step(1);
      else if (key === "ArrowUp") step(-1);
      else if (takes && !shiftKey) choose(options[chosen]);
      else if (key === "Escape") leave();
      else return false;
      event.preventDefault();
      event.stopPropagation();
      return true;
    },
    field: {
      onSelect: follow,
      onBlur: leave,
      "aria-autocomplete": "list",
      "aria-controls": isOpen ? id : undefined,
      "aria-activedescendant": isOpen ? `${id}-${chosen}` : undefined,
    } as const,
    list: offer && (isOpen || help !== undefined) && (
      // Or the field would lose the keyboard, and the list would close. That goes for
      // what is between the options too, and for the bar that scrolls them.
      // biome-ignore lint/a11y/noStaticElementInteractions: it does nothing.
      <div className="mentions" onMouseDown={(event) => event.preventDefault()}>
        {isOpen && (
          <div
            role="listbox"
            id={id}
            // It can be scrolled, and browsers make that a stop for the Tab key.
            tabIndex={-1}
            aria-label={offer.label}
            aria-describedby={help === undefined ? undefined : `${id}-help`}
          >
            {offer.groups.map(({ label, all }) =>
              label === undefined ? (
                all.map(drawn)
              ) : all.length === 0 ? null : (
                // biome-ignore lint/a11y/useSemanticElements: these are no fields.
                <div role="group" key={label} aria-label={label}>
                  <p className="note mentions-group" aria-hidden="true">
                    {label}
                  </p>
                  {all.map(drawn)}
                </div>
              ),
            )}
          </div>
        )}
        {help !== undefined && (
          <p
            className="note mentions-help"
            id={`${id}-help`}
            // Alone it is all that there is to hear.
            role={isOpen ? undefined : "status"}
          >
            {help}
          </p>
        )}
      </div>
    ),
  };
}
