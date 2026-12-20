// A terminal in a page: the emulator, what it has to say below it, and the
// questions it asks. It fills whatever it is put into.
//
//   <TerminalPane id={terminal} shown name="Shell" />

import { useEffect, useId, useRef, useState } from "react";
import { FROM_TERMINAL } from "../../preload/address.ts";
import { useSetting } from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import { OpenLinks } from "../settings/parts/open-links.tsx";
import { Button } from "../settings/parts/parts.tsx";
import { useEngineStatus } from "../shell/engine.ts";
import { clearAttention, wantsAttention } from "./attention.ts";
import { isFinishing, refreshTerminal, useTerminal } from "./data.ts";
import { TerminalView, type ViewState } from "./emulator/view.ts";
import type { Link } from "./input/links.ts";
import type { Paste } from "./input/paste.ts";
import { PasteQuestion } from "./input/paste-question.tsx";
import { readLook, watchTokens } from "./look.ts";
import "./terminal.css";
import { noteOn, untyped } from "./words.ts";

/** How often to look whether a program that prints nothing has finished. */
const LOOK_MS = 3_000;
const RECONNECT_MS = 200;
/** Control-Q, which lets go of output that Control-S has stopped. */
const RESUME = "\x11";

export function TerminalPane({
  id,
  name,
  shown,
  turned = 0,
  onTitle,
  onClose,
}: {
  /** Of the terminal in the engine. Give it as the `key` too. */
  id: string;
  /** For a screen reader: what this is. */
  name: string;
  /** One that is not shown goes on, and costs no graphics memory. */
  shown: boolean;
  /** Each time this grows, the keyboard goes to the terminal. */
  turned?: number;
  /** The program gave itself another name. */
  onTitle?: (title: string) => void;
  /** Offered when nothing is left in it. */
  onClose?: () => void;
}) {
  const place = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<TerminalView>();
  const [state, setState] = useState<ViewState>({ is: "opening" });
  const [question, setQuestion] = useState<Question>();
  const [readAloud, setReadAloud] = useReadAloud();
  const size = useSetting("look.mono_size");
  const terminal = useTerminal(id);
  const connected = useEngineStatus().state === "connected";
  const help = useId();

  // What changes while it is there. The view itself is made once.
  const now = useRef({ shown, onTitle, size, readAloud });
  now.current = { shown, onTitle, size, readAloud };

  useEffect(() => {
    const { current } = now;
    const made = new TerminalView(
      id,
      readLook(current.size, current.readAloud),
      {
        state: setState,
        title: (title) => now.current.onTitle?.(title),
        bell: () => {
          if (!now.current.shown || !document.hasFocus()) wantsAttention(id);
        },
        paste: (paste) => setQuestion(aboutPaste(paste)),
        link: (link) => setQuestion(aboutLinks([link])),
        untyped: (code) => {
          const text = untyped(code);
          if (text !== undefined) toast({ text });
        },
      },
    );
    made.show(current.shown);
    if (place.current) void made.open(place.current);
    setView(made);
    return () => made.dispose();
  }, [id]);

  useEffect(() => view?.show(shown), [view, shown]);
  useEffect(() => {
    if (turned > 0) view?.focus();
  }, [view, turned]);
  useEffect(() => {
    if (!shown) return;
    const seen = () => clearAttention(id);
    if (document.hasFocus()) seen();
    window.addEventListener("focus", seen);
    return () => window.removeEventListener("focus", seen);
  }, [id, shown]);

  useEffect(() => {
    const look = () => void view?.setLook(readLook(size, readAloud));
    look();
    return watchTokens(look);
  }, [view, size, readAloud]);

  // The textarea is made by xterm.js, which has a name of its own for it.
  useEffect(() => {
    const field = state.is !== "opening" ? view?.term.textarea : undefined;
    field?.setAttribute("aria-label", name);
    field?.setAttribute("aria-describedby", help);
  }, [view, state, name, help]);

  // The same engine still has it, and another one says what became of it.
  useEffect(() => {
    if (!connected || state.is !== "lost") return;
    // The app can hear of a new connection before it hears of the lost one.
    const timer = setTimeout(() => void view?.connect(), RECONNECT_MS);
    return () => clearTimeout(timer);
  }, [connected, state, view]);
  useEffect(() => {
    if (state.is === "refused" || state.is === "finished") refreshTerminal(id);
  }, [id, state]);

  const finishing = useFinishing(id, view, shown && state.is === "live");
  const note = noteOn(state, terminal, finishing);
  // A dialog says a moment later that it was closed. The next one stays.
  const close = () => {
    setQuestion((now) => (now?.number === question?.number ? undefined : now));
    view?.focus();
  };

  return (
    <section
      className="terminal-pane"
      aria-label={name}
      data-state={state.is}
      aria-busy={state.is === "opening"}
    >
      <div className="terminal-tools">
        <Button
          weight="quiet"
          onClick={() => view && setQuestion(aboutLinks(view.links()))}
          aria-haspopup="dialog"
        >
          Links on this screen
        </Button>
        <Button
          weight="quiet"
          aria-pressed={readAloud}
          onClick={() => setReadAloud(!readAloud)}
        >
          Read output to a screen reader
        </Button>
      </div>
      <div className="terminal-well">
        <div className="terminal-place" ref={place} />
      </div>
      <p className="unseen" id={help}>
        Keys go to the program, also Tab. Command and Up Arrow leaves the
        terminal.
      </p>
      <div className="terminal-note" role="status">
        {note && (
          <>
            <p>{note.text}</p>
            {note.offer === "resume" && (
              <Button onClick={() => view?.type(RESUME)}>Show the rest</Button>
            )}
            {note.offer === "retry" && (
              <Button onClick={() => void view?.connect()}>Try again</Button>
            )}
            {onClose && (note.over || note.offer !== undefined) && (
              <Button weight="quiet" onClick={onClose}>
                Close
              </Button>
            )}
          </>
        )}
      </div>
      {question?.paste && (
        <PasteQuestion
          key={question.number}
          paste={question.paste}
          insert={() => view?.insert(question.paste)}
          close={close}
        />
      )}
      {question?.links && (
        <OpenLinks
          key={question.number}
          links={question.links}
          from={FROM_TERMINAL}
          close={close}
        >
          {question.links.length > 0 && (
            <p>
              A program printed{" "}
              {question.links.length === 1 ? "this address" : "these"}. Open
              only what you expected.
            </p>
          )}
        </OpenLinks>
      )}
    </section>
  );
}

/** Each is another one, also when it is about the same. */
type Question = { number: number } & (
  | { paste: Paste; links?: never }
  | { links: readonly Link[]; paste?: never }
);
let questions = 0;
const aboutPaste = (paste: Paste): Question => ({
  number: ++questions,
  paste,
});
const aboutLinks = (links: readonly Link[]): Question => ({
  number: ++questions,
  links,
});

/**
 * True while the program has finished and waits for its output to be taken. No
 * event says so, because in the engine it has not ended. So it is asked for,
 * and only of a terminal that is seen and prints nothing.
 */
function useFinishing(
  id: string,
  view: TerminalView | undefined,
  watching: boolean,
): boolean {
  const [finishing, setFinishing] = useState(false);
  useEffect(() => {
    if (!watching || view === undefined) return;
    let wanted = true;
    const look = async () => {
      const isQuiet = performance.now() - view.movedAt > LOOK_MS / 2;
      if (document.hidden) return;
      const now = isQuiet && (await isFinishing(id).catch(() => false));
      if (wanted) setFinishing(now);
    };
    void look();
    const timer = setInterval(() => void look(), LOOK_MS);
    return () => {
      wanted = false;
      clearInterval(timer);
      setFinishing(false);
    };
  }, [id, view, watching]);
  return finishing;
}

// For all terminals of this window. The engine has no setting for it.
let aloud = false;
const listeners = new Set<(aloud: boolean) => void>();

function useReadAloud(): [boolean, (on: boolean) => void] {
  const [now, setNow] = useState(aloud);
  useEffect(() => {
    listeners.add(setNow);
    return () => {
      listeners.delete(setNow);
    };
  }, []);
  return [
    now,
    (on) => {
      aloud = on;
      for (const listener of listeners) listener(on);
    },
  ];
}
