// What was said, as far as it is near to what is seen.
//
// Only the chunks around the visible part are in the page. Each of the others is
// an empty box of the height that it had, so the scroll bar stays as it is.
//
// Where the reader is:
//
// - At the end, the view goes along with what is added there. Going up ends
//   that, and coming back to the end, or sending something, begins it again.
// - Anywhere else nothing that happens moves what is being read. What changes
//   above it is made up for, by the browser or, for an earlier part that is put
//   in at the very top, here.
// - When something in a message is opened, as much of it comes into view as there
//   is room for, but what was pressed never leaves it.

import {
  Component,
  type KeyboardEvent,
  type MouseEvent,
  memo,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Button, Problem } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import {
  type Chunk,
  type Conversation,
  newSince,
  type Position,
} from "./data/conversation.ts";
import { useShown } from "./data/talk.ts";

/** Nearer to the end than this is at the end, in pixels. */
const AT_END = 8;
/** How long to wait for a message that is far away, in frames. */
const FRAMES = 120;
/** How far beyond the visible part messages are in the page. */
const MARGIN = "1200px 0px";

export interface LogHandle {
  toEnd(): void;
  /** Go to a message that the conversation has, with the keyboard. */
  toMessage(id: string): Promise<void>;
  /** Only bring it there. The keyboard stays where it is. */
  bring(id: string): Promise<void>;
  /** What scrolls. */
  box(): HTMLElement | null;
  focus(): void;
}

/** Calls back when an element comes near to what is seen, and when it goes. */
class Nearness {
  readonly #observer: IntersectionObserver;
  readonly #watched = new Map<Element, (near: boolean) => void>();

  constructor(root: Element) {
    this.#observer = new IntersectionObserver(
      (entries) => {
        for (const { target, isIntersecting } of entries)
          this.#watched.get(target)?.(isIntersecting);
      },
      { root, rootMargin: MARGIN },
    );
  }

  watch(element: Element, tell: (near: boolean) => void): () => void {
    this.#watched.set(element, tell);
    this.#observer.observe(element);
    return () => {
      this.#watched.delete(element);
      this.#observer.unobserve(element);
    };
  }

  end(): void {
    this.#observer.disconnect();
  }
}

export function Log({
  conversation,
  label,
  item,
  begins,
  children,
  ref,
}: {
  conversation: Conversation;
  label: string;
  /** Has to come from `useCallback`, or every drawing draws everything. */
  item: (id: string) => ReactNode;
  /** Before the first message of all. */
  begins?: ReactNode;
  /** After the last one. */
  children?: ReactNode;
  ref?: RefObject<LogHandle | null>;
}) {
  const { chunks, more, earlier } = useShown(conversation);
  const scroller = useRef<HTMLElement>(null);
  const content = useRef<HTMLDivElement>(null);
  /** Whether the view goes along with the end. */
  const follows = useRef(conversation.position === undefined);
  const last = useRef(0);
  const width = useRef(0);
  const [away, setAway] = useState(!follows.current);
  const down = useRef<HTMLButtonElement>(null);
  const [nearness, setNearness] = useState<Nearness>();
  const fresh = away ? newSince(conversation.leftAt, chunks) : 0;
  const toTheEnd = fresh > 0 ? `Go to the end, ${fresh} new` : "Go to the end";

  // The way down goes once nobody needs it, and the keyboard may be on it.
  const tellAway = useCallback(
    (away: boolean) => {
      if (!away && down.current?.contains(document.activeElement))
        scroller.current?.focus({ preventScroll: true });
      conversation.leftAt = away
        ? (conversation.leftAt ?? lastOf(conversation))
        : undefined;
      setAway(away);
    },
    [conversation],
  );
  const goDown = useCallback((box: HTMLElement) => {
    box.scrollTop = box.scrollHeight;
    last.current = box.scrollTop;
  }, []);
  // Asked after each scroll event and before the view goes along, because the
  // event can come after that. Then somebody who went up would be taken back.
  const look = useCallback(
    (box: HTMLElement) => {
      const left = box.scrollHeight - box.clientHeight - box.scrollTop;
      const by = box.scrollTop - last.current;
      last.current = box.scrollTop;
      // In a wider or narrower window the text gets shorter and longer, and the
      // browser goes up in between. That is no step of the user.
      const isAsWide = box.clientWidth === width.current;
      width.current = box.clientWidth;
      if (!isAsWide && follows.current) return;
      // An event can be late, and tell of a move that is known already. And when
      // it only got longer the user has gone nowhere.
      if (by === 0) return;
      // The first step up counts, or the next piece of a reply takes it back.
      // When it got shorter the browser goes up, and that leads to the very end.
      if (by < 0 && left > 1) follows.current = false;
      else if (left <= AT_END) follows.current = true;
      tellAway(!follows.current);
    },
    [tellAway],
  );
  // A key or the wheel begins a movement that shows only frames later. Going
  // along with the end before that would end it, so it counts right away.
  const leave = () => {
    const box = scroller.current;
    if (!box || box.scrollTop <= 0) return;
    follows.current = false;
    tellAway(true);
  };
  const toEnd = useCallback(() => {
    follows.current = true;
    tellAway(false);
    if (scroller.current) goDown(scroller.current);
  }, [goDown, tellAway]);
  const bring = useCallback(
    async (id: string, then?: (message: HTMLElement) => void) => {
      const box = scroller.current;
      const at = conversation
        .shown()
        .chunks.findIndex(({ ids }) => ids.includes(id));
      if (!box || at < 0) return;
      follows.current = false;
      tellAway(true);
      // Its part can be far away, and comes into the page once it is near.
      for (let tries = 0; tries < FRAMES; tries++) {
        const message = box.querySelector<HTMLElement>(
          `[data-message="${CSS.escape(id)}"]`,
        );
        const target = message ?? box.querySelectorAll(".chunk")[at];
        if (!target) return;
        const top = target.getBoundingClientRect().top;
        const edge = box.getBoundingClientRect().top;
        // With some of what was said before it.
        box.scrollTop += top - edge - box.clientHeight / 4;
        last.current = box.scrollTop;
        if (message) {
          then?.(message);
          return;
        }
        await new Promise(requestAnimationFrame);
      }
    },
    [conversation, tellAway],
  );
  useImperativeHandle(
    ref,
    () => ({
      toEnd,
      toMessage: (id) => bring(id, point),
      bring: (id) => bring(id),
      box: () => scroller.current,
      focus: () => scroller.current?.focus(),
    }),
    [toEnd, bring],
  );

  useLayoutEffect(() => {
    const nearness = new Nearness(scroller.current as Element);
    setNearness(nearness);
    return () => nearness.end();
  }, []);

  // Where the user was the last time, or the end. Nothing can be there yet.
  const isThere = chunks.length > 0;
  useLayoutEffect(() => {
    const box = scroller.current as HTMLElement;
    const { position } = conversation;
    if (position) {
      restore(box, position);
      conversation.leftAt ??= lastOf(conversation);
    } else goDown(box);
    last.current = box.scrollTop;
    if (!isThere) return;
    return () => {
      conversation.position = follows.current
        ? undefined
        : positionIn(box, conversation);
    };
  }, [conversation, goDown, isThere]);

  /** What was pressed in a message, until the page has been drawn with it. */
  const pressed = useRef<readonly Element[]>([]);
  const press = ({ target }: MouseEvent) => {
    if (!(target instanceof Element)) return;
    const message = target.closest("[data-message]");
    const button = message && target.closest("button");
    if (!button) return;
    // The button can be gone then, and what it is in is still there.
    const now = [button, button.closest("li"), message].filter((it) => !!it);
    pressed.current = now;
    // Whatever makes the page longer later than that has nothing to do with it.
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        if (pressed.current === now) pressed.current = [];
      }),
    );
  };
  const showOpened = useCallback(
    (box: HTMLElement, opened: Element) => {
      const { top, bottom } = box.getBoundingClientRect();
      const message = opened.closest("[data-message]") ?? opened;
      const below = follows.current
        ? box.scrollHeight - box.clientHeight - box.scrollTop
        : message.getBoundingClientRect().bottom - bottom;
      const room = opened.getBoundingClientRect().top - top - AT_END;
      if (below > 0 && room > 0) box.scrollTop += Math.min(below, room);
      last.current = box.scrollTop;
      const left = box.scrollHeight - box.clientHeight - box.scrollTop;
      follows.current = left <= AT_END;
      tellAway(!follows.current);
    },
    [tellAway],
  );

  // Everything that can make it higher or lower: a message, a piece of one, a
  // wider window, a larger text, a higher field below it.
  useLayoutEffect(() => {
    const box = scroller.current as HTMLElement;
    const follow = () => {
      const opened = pressed.current.find((it) => it.isConnected);
      pressed.current = [];
      if (opened) {
        showOpened(box, opened);
        return;
      }
      if (follows.current) look(box);
      if (follows.current) goDown(box);
    };
    const observer = new ResizeObserver(follow);
    observer.observe(box);
    observer.observe(content.current as Element);
    return () => observer.disconnect();
  }, [goDown, look, showOpened]);

  return (
    <div className="log-frame">
      <section
        ref={scroller}
        className="log"
        aria-label={label}
        aria-description="Press Enter to go from message to message with the arrow keys."
        // biome-ignore lint/a11y/noNoninteractiveTabindex: it scrolls, also by keys.
        tabIndex={0}
        onClickCapture={press}
        onScroll={({ currentTarget }) => look(currentTarget)}
        onKeyDown={(event) => {
          step(event);
          if (!event.defaultPrevented && goesUp(event)) leave();
        }}
        onWheel={({ deltaY }) => deltaY < 0 && leave()}
      >
        <Steady scroller={scroller} first={chunks[0]?.key} follows={follows}>
          <div className="log-content" ref={content}>
            {more ? (
              <Earlier
                key={chunks[0]?.key}
                nearness={nearness}
                state={earlier}
                ask={() => void conversation.loadEarlier()}
              />
            ) : (
              begins
            )}
            {chunks.map((chunk) => (
              <ChunkView
                key={chunk.key}
                chunk={chunk}
                conversation={conversation}
                nearness={nearness}
                item={item}
              />
            ))}
            {children}
          </div>
        </Steady>
      </section>
      {away && (
        <div className="to-end">
          <Button
            ref={down}
            aria-label={toTheEnd}
            title={toTheEnd}
            data-new={fresh > 0 || undefined}
            onClick={toEnd}
          >
            {fresh > 0 && (
              <span aria-hidden="true">{fresh.toLocaleString("en")} new</span>
            )}
            <DownIcon />
          </Button>
        </div>
      )}
    </div>
  );
}

const DownIcon = () => (
  <Icon>
    <path d="M8 3v10M4 9l4 4 4-4" />
  </Icon>
);

const ChunkView = memo(function ChunkView({
  chunk: { key, ids },
  conversation,
  nearness,
  item,
}: {
  chunk: Chunk;
  conversation: Conversation;
  nearness: Nearness | undefined;
  item: (id: string) => ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const { heights, position } = conversation;
  const [near, setNear] = useState(
    () =>
      !heights.has(key) ||
      (position !== undefined && ids.includes(position.id)),
  );
  useLayoutEffect(() => {
    const element = box.current;
    if (!element || !nearness) return;
    return nearness.watch(element, (near) => {
      if (!near) {
        // Nobody should lose what they have selected, or their place.
        if (isInUse(element)) return;
        const { height } = element.getBoundingClientRect();
        if (element.childElementCount > 0) heights.set(key, height);
      }
      setNear(near);
    });
  }, [nearness, heights, key]);
  return (
    <div
      ref={box}
      className="chunk"
      style={near ? undefined : { height: heights.get(key) }}
    >
      {near && ids.map(item)}
    </div>
  );
});

function isInUse(element: Element): boolean {
  const selection = getSelection();
  return (
    element.contains(document.activeElement) ||
    (selection !== null &&
      !selection.isCollapsed &&
      selection.containsNode(element, true))
  );
}

function Earlier({
  nearness,
  state,
  ask,
}: {
  nearness: Nearness | undefined;
  state: "idle" | "asking" | "failed";
  ask: () => void;
}) {
  const line = useRef<HTMLDivElement>(null);
  const latest = useRef(ask);
  latest.current = ask;
  useEffect(() => {
    if (!line.current || !nearness) return;
    return nearness.watch(line.current, (near) => near && latest.current());
  }, [nearness]);
  return (
    <div className="log-earlier" ref={line}>
      {state === "failed" ? (
        <>
          <Problem>What was said before this could not be loaded.</Problem>
          <Button onClick={ask}>Try again</Button>
        </>
      ) : (
        <p className="soft">Loading what was said before this</p>
      )}
    </div>
  );
}

/**
 * The keyboard goes to it, and it has a frame until the keyboard goes on. The
 * browser draws none by itself for somebody who uses the mouse.
 */
function point(message: HTMLElement): void {
  message.focus({ preventScroll: true });
  message.dataset.pointed = "";
  message.addEventListener("blur", () => delete message.dataset.pointed, {
    once: true,
  });
}

const lastOf = (conversation: Conversation) =>
  conversation.shown().chunks.at(-1)?.ids.at(-1);

const messagesIn = (box: Element) =>
  box.querySelectorAll<HTMLElement>("[data-message]");

interface Seen {
  element: HTMLElement;
  top: number;
}

/** The first of these that can be seen, and where it is in the box. */
function firstSeen(
  box: HTMLElement,
  all: Iterable<HTMLElement>,
): Seen | undefined {
  const edge = box.getBoundingClientRect().top;
  for (const element of all) {
    const { top, bottom } = element.getBoundingClientRect();
    if (bottom > edge) return { element, top: top - edge };
  }
  return undefined;
}

function positionIn(
  box: HTMLElement,
  conversation: Conversation,
): Position | undefined {
  const { element, top } = firstSeen(box, messagesIn(box)) ?? {};
  const id = element?.dataset.message;
  if (id === undefined || top === undefined) return undefined;
  const place = conversation.message(id)?.message.place;
  return place == null ? undefined : { id, place, offset: top };
}

function restore(box: HTMLElement, { id, offset }: Position): void {
  for (const element of messagesIn(box))
    if (element.dataset.message === id) {
      const edge = box.getBoundingClientRect().top;
      box.scrollTop += element.getBoundingClientRect().top - edge - offset;
    }
}

/**
 * Keeps what is seen where it is when something is put in before it. The browser
 * does so by itself, but not at the very top, which is where a reader is who
 * goes up as far as there is.
 */
class Steady extends Component<{
  scroller: RefObject<HTMLElement | null>;
  first: number | undefined;
  follows: RefObject<boolean>;
  children: ReactNode;
}> {
  override getSnapshotBeforeUpdate(before: Steady["props"]) {
    const { scroller, first, follows } = this.props;
    const box = scroller.current;
    if (before.first === first || follows.current || !box) return null;
    // The message can go in the same step, when its part was far away a moment
    // ago. The frame of that part never does.
    const parts = box.querySelectorAll<HTMLElement>(".chunk");
    return [firstSeen(box, messagesIn(box)), firstSeen(box, parts)];
  }

  override componentDidUpdate(
    _before: unknown,
    _state: unknown,
    both: readonly (Seen | undefined)[] | null,
  ) {
    const box = this.props.scroller.current;
    const seen = both?.find((each) => each?.element.isConnected);
    if (!seen || !box) return;
    const edge = box.getBoundingClientRect().top;
    const { top } = seen.element.getBoundingClientRect();
    box.scrollTop += top - edge - seen.top;
  }

  override render() {
    return this.props.children;
  }
}

/** Keys with which the browser scrolls up. */
const goesUp = ({ key, shiftKey, target, currentTarget }: KeyboardEvent) =>
  ["Home", "PageUp", "ArrowUp"].includes(key) ||
  // On a button it is a click.
  (key === " " && shiftKey && target === currentTarget);

/**
 * From message to message with the arrows, once one of them has the keyboard.
 * Tab leads into the message and then out of all of them.
 */
function step(event: KeyboardEvent<HTMLElement>): void {
  const { key, target, currentTarget, altKey, ctrlKey, metaKey } = event;
  if (altKey || ctrlKey || metaKey || !(target instanceof HTMLElement)) return;
  const all = [...messagesIn(currentTarget)];
  // After a click on a message the arrows scroll, as they do everywhere.
  const at = target.matches(":focus-visible") ? all.indexOf(target) : -1;
  let next: HTMLElement | undefined;
  if (target === currentTarget && key === "Enter") {
    // The last one that can be seen.
    const edge = currentTarget.getBoundingClientRect().bottom;
    next = all.findLast((each) => each.getBoundingClientRect().top < edge);
  } else if (at >= 0) {
    if (key === "ArrowUp") next = all[at - 1];
    if (key === "ArrowDown") next = all[at + 1];
    if (key === "Escape") next = currentTarget;
  }
  if (next === undefined) return;
  event.preventDefault();
  next.focus({ preventScroll: true });
  if (next !== currentTarget) next.scrollIntoView({ block: "nearest" });
}
