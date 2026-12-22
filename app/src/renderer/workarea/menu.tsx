// Menus that open at what they are about. The browser keeps them on top of
// everything, closes them with Escape or a click elsewhere, and gives the
// keyboard back to where it was.

import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
} from "react";
import { type Action, shortcutOf, signsOf } from "./keys.ts";

/** What it opens at, in pixels of the window. */
export type Anchor = Pick<DOMRect, "x" | "y" | "width" | "height">;

export const anchorOf = (element: Element | null | undefined): Anchor =>
  element?.getBoundingClientRect() ?? { x: 0, y: 0, width: 0, height: 0 };

const EDGE = 8;

/** Something that lies on top of the page, below `at` or where there is room. */
export function Popover({
  at,
  role,
  label,
  onKeyDown,
  close,
  children,
}: {
  at: Anchor;
  role: "menu" | "dialog";
  label: string;
  onKeyDown?: (event: KeyboardEvent<HTMLDivElement>) => void;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  // Before it is drawn, so it doesn't jump, and again when it grows.
  useLayoutEffect(() => {
    const it = ref.current;
    if (it === null) return;
    if (!it.matches(":popover-open")) it.showPopover();
    const place = () => {
      const { width, height } = it.getBoundingClientRect();
      const x = Math.min(at.x, window.innerWidth - width - EDGE);
      const below = at.y + at.height + 2;
      const isTooLow = below + height > window.innerHeight - EDGE;
      const y = isTooLow ? window.innerHeight - height - EDGE : below;
      it.style.insetInlineStart = `${Math.max(EDGE, x)}px`;
      it.style.insetBlockStart = `${Math.max(EDGE, y)}px`;
    };
    place();
    const sizes = new ResizeObserver(place);
    sizes.observe(it);
    return () => sizes.disconnect();
  }, [at]);
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions lint/a11y/useAriaPropsSupportedByRole: it has one of two roles.
    <div
      ref={ref}
      popover="auto"
      className="work-popover"
      role={role}
      aria-label={label}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      onToggle={(event) => {
        if (event.newState === "closed") close();
      }}
    >
      {children}
    </div>
  );
}

export interface MenuItem {
  /** Different from all others in the menu. */
  id: string;
  /** Said by a screen reader, and what typing a letter looks for. */
  name: string;
  /** Instead of the name, for everybody who sees it. */
  shown?: ReactNode;
  icon?: ReactNode;
  /** At the end of the row, and never cut. */
  aside?: ReactNode;
  action?: Action;
  /** It is the one that is on display now. */
  isCurrent?: boolean;
  run: () => void;
}

export interface MenuGroup {
  title?: string;
  items: readonly MenuItem[];
}

/** Groups without an item are left out. */
export function Menu({
  at,
  label,
  title,
  groups,
  note,
  start,
  close,
}: {
  at: Anchor;
  label: string;
  /** What it is about, for everybody who sees it. */
  title?: ReactNode;
  groups: readonly MenuGroup[];
  note?: ReactNode;
  /** The id of the item that the keyboard starts at. Otherwise it is the first. */
  start?: string | undefined;
  close: () => void;
}) {
  const list = useRef<HTMLDivElement>(null);
  const id = useId();
  // biome-ignore lint/correctness/useExhaustiveDependencies: where it starts, once.
  useEffect(() => {
    const all = itemsIn(list.current);
    const first = all.find((item) => item.dataset.item === start) ?? all[0];
    first?.focus();
  }, []);
  return (
    <Popover
      at={at}
      role="menu"
      label={label}
      close={close}
      onKeyDown={(event) => walk(event, itemsIn(list.current))}
    >
      {title !== undefined && (
        <div className="work-menu-head" aria-hidden="true">
          {title}
        </div>
      )}
      <div ref={list} className="work-menu">
        {groups.map(
          ({ title, items }, index) =>
            items.length > 0 && (
              // biome-ignore lint/suspicious/noArrayIndexKey: they stay in their order.
              <MenuPart key={index} id={`${id}${index}`} title={title}>
                {items.map((item) => (
                  <Item key={item.id} item={item} />
                ))}
              </MenuPart>
            ),
        )}
      </div>
      {note !== undefined && <p className="work-menu-note">{note}</p>}
    </Popover>
  );
}

function MenuPart({
  id,
  title,
  children,
}: {
  id: string;
  title: string | undefined;
  children: ReactNode;
}) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset is no part of a menu.
    <div
      role="group"
      className="work-menu-part"
      aria-labelledby={title === undefined ? undefined : id}
    >
      {title !== undefined && (
        <div className="work-menu-title" id={id} aria-hidden="true">
          {title}
        </div>
      )}
      {children}
    </div>
  );
}

function Item({ item }: { item: MenuItem }) {
  const { id, name, shown, icon, aside, action, isCurrent, run } = item;
  return (
    <button
      type="button"
      role="menuitem"
      tabIndex={-1}
      className="work-menu-item"
      data-item={id}
      data-name={name}
      aria-label={shown === undefined ? undefined : name}
      aria-current={isCurrent || undefined}
      aria-keyshortcuts={action && shortcutOf(action)}
      onClick={({ currentTarget }) => {
        hide(currentTarget);
        run();
      }}
      // The mouse and the keyboard are at one item together.
      onPointerMove={({ currentTarget }) => currentTarget.focus()}
    >
      {icon !== undefined && <span className="work-menu-icon">{icon}</span>}
      {/* The space is for whoever reads the text in one piece. */}
      <span className="work-menu-name">{shown ?? name}</span>{" "}
      {(aside || action) && (
        <span className="work-menu-aside" aria-hidden="true">
          {aside ?? (action && signsOf(action))}
        </span>
      )}
    </button>
  );
}

/**
 * Close the popover that this is in. It gives the keyboard back first, so what
 * is done next can take it somewhere else.
 */
export const hide = (inside: Element): void =>
  inside.closest<HTMLElement>("[popover]")?.hidePopover();

const itemsIn = (list: HTMLElement | null): HTMLElement[] => [
  ...(list?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
];

/** The keys of every menu: up and down, the first, the last, and letters. */
function walk(
  event: KeyboardEvent<HTMLElement>,
  items: readonly HTMLElement[],
): void {
  const at = items.indexOf(document.activeElement as HTMLElement);
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  const by = (step: number) => items[(at + step + items.length) % items.length];
  let to: HTMLElement | undefined;
  if (event.key === "ArrowDown") to = by(1);
  else if (event.key === "ArrowUp") to = at < 0 ? items.at(-1) : by(-1);
  else if (event.key === "Home") to = items[0];
  else if (event.key === "End") to = items.at(-1);
  else if (event.key === "Tab") hide(event.currentTarget);
  else if (event.key.length === 1 && event.key !== " ") {
    const letter = event.key.toLowerCase();
    const rest = [...items.slice(at + 1), ...items.slice(0, at + 1)];
    to = rest.find(({ dataset }) =>
      dataset.name?.toLowerCase().startsWith(letter),
    );
  } else return;
  event.preventDefault();
  to?.focus();
}
