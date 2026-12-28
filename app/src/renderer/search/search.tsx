// Command and K: one field that finds everything, over whatever is on the
// screen. The keyboard stays in the field. The arrows choose, Return does what
// the bottom line says, Tab shows one kind at a time, and Escape goes back to
// where the user was.
//
// What is typed goes to the engine on this Mac and nowhere else, and nothing of
// it is kept once the search is closed.

import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";
import { marked } from "../identifiers/names.tsx";
import { explain, explainUndone } from "../nav/data/problems.ts";
import { listen, useAll } from "../nav/data/workspace.ts";
import { goTo } from "../nav/places.ts";
import { useHere } from "../nav/sidebar.tsx";
import { useRunning } from "../running/data.ts";
import { Problem } from "../settings/parts/parts.tsx";
import { call, useEngineStatus } from "../shell/engine.ts";
import { lookOnce, useLooks } from "../tools/found.ts";
import { useRepositories } from "../workspaces/data.ts";
import { installed } from "../workspaces/then-open.tsx";
import { browse } from "./data/browse.ts";
import { Finder, type Found } from "./data/finder.ts";
import type { Known } from "./data/known.ts";
import {
  type Asked,
  arrange,
  firstOf,
  type Inside,
  KINDS,
  type Kind,
  type Listing,
  MOST,
  type Row,
  rowsOf,
} from "./data/results.ts";
import {
  hasTooManyWords,
  lineIn,
  MOST_WORDS,
  typedWords,
} from "./data/words.ts";
import { BEGINNINGS, EVERYTHING_THAT_RUNS, ownOf, useOwn } from "./entries.ts";
import { type FilesNear, useFilesNear } from "./files.ts";
import {
  addressOfThing,
  doesOf,
  findInside,
  isPlace,
  openFound,
  openMessage,
  openPlanFound,
  startAbout,
} from "./go.ts";
import { SearchIcon } from "./icons.tsx";
import { List, optionId } from "./list.tsx";
import { closeSearch, openDialog, useSearchState } from "./open.ts";
import { Preview, useRead } from "./preview.tsx";
import { useLastUsed } from "./recent.ts";
import { runningEntries, useNamed, useTools } from "./running.tsx";
import { workEntries } from "./work.ts";
import "./search.css";

/** Somebody to ask, and what happens then. The app has nobody like that yet. */
export type Assistant = Asked & { ask: (words: string) => void };

export function Search({ assistant }: { assistant?: Assistant }) {
  const open = useSearchState((state) => state.open);
  return (
    <>
      <NotHere />
      {open && <Overlay assistant={assistant} />}
    </>
  );
}

/** A key that leads away while something else asks: see `sayInDialog`. */
function NotHere() {
  const { says, times } = useSearchState((state) => state.refused);
  const [place, setPlace] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (times === 0) return;
    const dialog = openDialog();
    setPlace(dialog);
    const forget = () => setPlace(null);
    dialog?.addEventListener("close", forget);
    return () => dialog?.removeEventListener("close", forget);
  }, [times]);
  if (!place?.isConnected) return null;
  return createPortal(
    <p key={times} className="note" role="alert">
      {says}
    </p>,
    place,
  );
}

/** Below that there is no room for both. The style says the same. */
const WIDE = "(width >= 900px)";

function useIsWide(): boolean {
  const query = useMemo(() => window.matchMedia(WIDE), []);
  return useSyncExternalStore(
    (changed) => {
      query.addEventListener("change", changed);
      return () => query.removeEventListener("change", changed);
    },
    () => query.matches,
  );
}

const TABS: readonly { id: Kind | undefined; label: string }[] = [
  { id: undefined, label: "All" },
  ...KINDS,
];

function Overlay({ assistant }: { assistant: Assistant | undefined }) {
  const id = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const beside = useRef<HTMLElement>(null);
  const isWide = useIsWide();
  const here = useHere();
  const [opened] = useState(() => Date.now());

  const [sessions, projects] = [useAll("sessions"), useAll("projects")];
  const [channels, agents] = [useAll("channels"), useAll("agents")];
  const known = useMemo<Known>(
    () => ({ sessions, projects, channels, agents }),
    [sessions, projects, channels, agents],
  );
  const used = useLastUsed(sessions);
  const own = useOwn();
  const repositories = useRepositories();
  const looks = useLooks();
  useEffect(lookOnce, []);
  const running = useNamed(useRunning());
  const tools = useTools(running);
  const entries = useMemo(
    () => [
      ...own,
      ...workEntries({
        projects: projects.values(),
        repositories: repositories.values(),
        tools: installed(looks),
        here: here.project,
        used: (used.order ?? []).flatMap(
          (id) => sessions.get(id)?.project_id ?? [],
        ),
      }),
      ...runningEntries(running),
    ],
    [
      own,
      projects,
      repositories,
      looks,
      here.project,
      used.order,
      sessions,
      running,
    ],
  );

  const [text, setText] = useState("");
  const [only, setOnly] = useState<Kind>();
  const last = used.order?.[0];
  const near =
    here.project ?? (last && sessions.get(last)?.project_id) ?? undefined;
  const { finder, found } = useFinder(near);
  const inside = useMemo<Inside | undefined>(() => {
    const project = near ? projects.get(near) : undefined;
    const session =
      here.project === near && here.session !== undefined
        ? here.session
        : used.order?.find((id) => sessions.get(id)?.project_id === near);
    return project?.workspace.state === "ready" && session !== undefined
      ? { project, session }
      : undefined;
  }, [near, projects, sessions, here.project, here.session, used.order]);
  const listing = useMemo(
    () =>
      typedWords(found.text).length === 0
        ? browse({
            only: found.only,
            recent: used.order,
            here: here.session,
            running: tools,
            everythingThatRuns: EVERYTHING_THAT_RUNS,
            beginnings: BEGINNINGS,
            entries,
            known,
          })
        : arrange({
            text: found.text,
            only: found.only,
            results: found.results,
            entries,
            known,
            inside,
            asked: assistant,
          }),
    [found, used.order, here.session, tools, entries, known, inside, assistant],
  );
  /** Whether the list is about what the field says. */
  const isCurrent = found.text === text && found.only === only;

  // The one that the user chose, or that must not change under their finger.
  const [chosen, setChosen] = useState<string>();
  const rows = useMemo(() => rowsOf(listing), [listing]);
  const row = rows.find(({ key }) => key === chosen) ?? firstOf(listing);
  const isIncomplete = found.missing !== undefined && isCurrent;
  useEffect(() => {
    // More comes later, and can come first. What is chosen now stays chosen.
    if (isIncomplete && row) setChosen(row.key);
  }, [isIncomplete, row]);
  const holdStill = useEffectEvent(() => setChosen(row?.key));
  useEffect(
    () =>
      listen((message) => {
        if (message.push !== "event" || message.kind !== "search.rebuilt")
          return;
        holdStill();
        finder.again();
      }),
    [finder],
  );
  // Nothing is held still for these. The same file in another copy of the
  // repository would stay chosen, and open the wrong one.
  const files = useFilesNear(near ? projects.get(near) : undefined, () =>
    finder.again(),
  );

  const read = useRead(isWide ? row : undefined);
  const settings: ReadonlyMap<string, unknown> = useAll("settings");
  /** Of a switch. */
  const isOn = (row: Row) => "id" in row && settings.get(row.id) === true;
  const does = row && doesOf(row, isOn(row));
  const [problem, setProblem] = useState<string>();

  // Opening and closing -----------------------------------------------------------

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element?.open) element?.showModal();
    // It gives the keyboard back to what had it.
    return () => element?.close();
  }, []);

  /** Not only once the event of it comes: the keys to open it can be next. */
  const close = () => {
    dialog.current?.close();
    closeSearch();
  };
  /** Closes first: what is behind can't be reached or read out before. */
  const leave = (then: () => void) => {
    close();
    then();
  };

  // What was typed --------------------------------------------------------------------

  /** Return came before the list that it is about. */
  const waits = useRef(false);
  const look = (text: string, only: Kind | undefined) => {
    setText(text);
    setOnly(only);
    setChosen(undefined);
    setProblem(undefined);
    finder.want({ text, only });
    field.current?.focus();
  };
  /** Not while more comes: what they mean can be in that. */
  const isThere = isCurrent && found.missing !== "late";
  const openWhenThere = useEffectEvent(() => {
    if (!waits.current || !isThere) return;
    waits.current = false;
    const best = firstOf(listing);
    if (best && isPlace(best)) open(best);
  });
  // biome-ignore lint/correctness/useExhaustiveDependencies: it is there when the list is another one.
  useEffect(() => openWhenThere(), [listing, isThere]);

  const isOpening = useRef(false);
  const open = (row: Row) => {
    if ("hit" in row) {
      const { kind, hit } = row;
      if (kind === "message") void show(hit.id);
      else if (kind === "file")
        leave(() => void openFound(hit, here, lineIn(text).line));
      else if (kind === "plan_document")
        leave(() => void openPlanFound(hit, here));
      else leave(() => goTo(addressOfThing(kind, hit)));
      return;
    }
    switch (row.kind) {
      case "more":
        return look(text, row.of);
      case "inside":
        return leave(() => void findInside(row.text, row.in));
      case "start":
        return leave(() => startAbout(row.text, here));
      case "assistant":
        return leave(() => assistant?.ask(text));
      default: {
        const own = ownOf(row);
        if (own?.flip === undefined) return leave(() => own?.run(here));
        setChosen(row.key);
        setProblem(undefined);
        own
          .flip(!isOn(row))
          .catch((error) => setProblem(explainUndone("Not changed.", error)));
      }
    }
  };
  /** Where a message stands is not in the index. */
  const show = async (id: string) => {
    if (isOpening.current) return;
    isOpening.current = true;
    try {
      const shown =
        read && "preview" in read && read.preview.kind === "message"
          ? read.preview
          : undefined;
      const { value } =
        shown?.message.id === id
          ? { value: shown }
          : await call("search.preview", { kind: "message", id });
      // The user can have closed it meanwhile.
      if (value.kind === "message" && dialog.current?.open)
        leave(() => openMessage(value.message));
    } catch (error) {
      setProblem(explain(error));
    } finally {
      isOpening.current = false;
    }
  };

  // The keys ----------------------------------------------------------------------------

  const move = (by: number) => {
    if (rows.length === 0) return;
    const at = rows.findIndex(({ key }) => key === row?.key);
    const next = at < 0 ? (by > 0 ? 0 : rows.length - 1) : at + by;
    setChosen(rows[(next + rows.length) % rows.length]?.key);
  };
  const narrow = (by: number) => {
    const at = TABS.findIndex(({ id }) => id === only);
    look(text, TABS[(at + by + TABS.length) % TABS.length]?.id);
  };
  const toPreview = (): boolean => {
    const first = beside.current?.querySelector<HTMLElement>(CONTROLS);
    first?.focus();
    return first != null;
  };
  const press = (event: KeyboardEvent<HTMLInputElement>) => {
    // Return and the arrows choose among the signs that are being written.
    if (event.nativeEvent.isComposing) return;
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const wasWaiting = waits.current;
    if (event.key !== "Shift") waits.current = false;
    const { selectionStart, selectionEnd } = event.currentTarget;
    const isAtEnd = selectionStart === text.length;
    switch (event.key) {
      case "ArrowDown":
        move(1);
        break;
      case "ArrowUp":
        move(-1);
        break;
      case "Tab":
        narrow(event.shiftKey ? -1 : 1);
        break;
      case "Enter":
        if (event.repeat) break;
        if (!isCurrent || wasWaiting) waits.current = true;
        else if (row) open(row);
        break;
      case "ArrowRight":
        if (event.shiftKey || !isAtEnd || !toPreview()) return;
        break;
      case "Backspace":
        // There is nothing left to delete but what the list is narrowed to.
        if (text !== "" || only === undefined || selectionEnd !== 0) return;
        look(text, undefined);
        break;
      default:
        return;
    }
    event.preventDefault();
  };
  /** Whoever goes on typing there means the field. */
  const pressBeside = (event: KeyboardEvent<HTMLElement>) => {
    const target = event.target as HTMLElement;
    const isLetter = event.key.length === 1 && event.key !== " ";
    if (event.metaKey || event.ctrlKey || event.altKey || !isLetter) return;
    if (!target.matches("select, input:not([type=radio], [type=checkbox])"))
      field.current?.focus();
  };

  const label = TABS.find((tab) => tab.id === only)?.label ?? "";
  return (
    <dialog
      ref={dialog}
      className="search"
      aria-label="Search"
      onClose={() => {
        // Unless it was opened again right away.
        if (!dialog.current?.open) closeSearch();
      }}
      // A press that begins inside and ends outside only marked some text.
      onPointerDown={(event: PointerEvent) => {
        if (event.target === dialog.current) close();
      }}
      // Escape.
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
    >
      <div className="search-panel">
        <div className="search-top">
          <SearchIcon />
          <input
            ref={field}
            type="text"
            role="combobox"
            aria-label="Search"
            aria-autocomplete="list"
            aria-expanded={rows.length > 0}
            aria-controls={rows.length > 0 ? `${id}-list` : undefined}
            aria-activedescendant={row && optionId(`${id}-list`, row)}
            aria-describedby={`${id}-keys`}
            placeholder={
              only === undefined
                ? "Find a file, a session, a message, a setting"
                : `Find in ${label.toLowerCase()}`
            }
            autoComplete="off"
            spellCheck={false}
            dir="auto"
            value={text}
            onChange={({ target }) => {
              waits.current = false;
              look(target.value, only);
            }}
            onKeyDown={press}
          />
          <button
            type="button"
            className="search-close"
            tabIndex={-1}
            onClick={close}
          >
            <span className="unseen">Close, </span>esc
          </button>
        </div>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset can't be a row. */}
        <div className="search-tabs" role="group" aria-label="Show only">
          {TABS.map((tab) => (
            <button
              key={tab.label}
              type="button"
              // The Tab key goes through them without leaving the field.
              tabIndex={-1}
              aria-pressed={tab.id === only}
              onPointerDown={(event) => event.preventDefault()}
              onClick={() => look(text, tab.id)}
            >
              {tab.label}
            </button>
          ))}
        </div>
        <div className="search-body">
          {/* The rows are about what was typed before until there are newer ones. */}
          <div
            className="search-found"
            aria-busy={!isCurrent}
            // For the measurement: what the rows are about.
            data-about={found.text}
            data-missing={found.missing}
          >
            <Notes
              found={found}
              listing={listing}
              known={known}
              files={files}
            />
            {problem !== undefined && <Problem>{problem}</Problem>}
            {rows.length > 0 && (
              <List
                id={`${id}-list`}
                listing={listing}
                chosen={row?.key}
                around={{ known, doing: used.doing, now: opened, isOn }}
                choose={setChosen}
                open={open}
              />
            )}
          </div>
          {isWide && row && (
            <section
              ref={beside}
              className="search-beside"
              aria-label="Preview"
              onKeyDown={pressBeside}
            >
              <Preview
                row={row}
                read={read}
                words={typedWords(found.text)}
                known={known}
                now={opened}
                does={does}
                open={() => open(row)}
                inSettings={() => leave(() => ownOf(row)?.run(here))}
              />
            </section>
          )}
        </div>
        <Keys
          id={`${id}-keys`}
          does={does}
          hasRows={rows.length > 0}
          hasPreview={isWide && row !== undefined}
        />
        <Count listing={listing} only={found.only} isCurrent={isCurrent} />
      </div>
    </dialog>
  );
}

/** What the arrow to the preview leads to. */
const CONTROLS =
  "button, select, input:is(:checked, :not([type=radio])):not(:disabled)";

/** `near` is the project whose files come first. */
function useFinder(near: string | undefined): {
  finder: Finder;
  found: Found;
} {
  const connected = useEngineStatus().state === "connected";
  const place = useRef(near);
  place.current = near;
  const [finder] = useState(
    () =>
      new Finder((asked) => {
        const query = { ...asked, text: lineIn(asked.text).text };
        const near = place.current;
        return call("search.query", near ? { ...query, near } : query);
      }),
  );
  useEffect(() => finder.connected(connected), [finder, connected]);
  useEffect(() => () => finder.forget(), [finder]);
  return { finder, found: useSyncExternalStore(finder.watch, finder.found) };
}

/** What Return does and how to get around, for everybody who looks for it. */
function Keys({
  id,
  does,
  hasRows,
  hasPreview,
}: {
  id: string;
  does: string | undefined;
  hasRows: boolean;
  hasPreview: boolean;
}) {
  return (
    <div className="search-keys" id={id}>
      {hasRows && (
        <span>
          <kbd aria-label="Up and down arrow">↑↓</kbd> move
        </span>
      )}
      {does !== undefined && (
        <span>
          <kbd aria-label="Return">↵</kbd>{" "}
          <span className="search-does">{does}</span>
        </span>
      )}
      <span>
        <kbd>tab</kbd> one kind at a time
      </span>
      {hasPreview && (
        <span>
          <kbd aria-label="Right arrow">→</kbd> into the preview
        </span>
      )}
      <span className="search-local">Searches an index kept on this Mac</span>
    </div>
  );
}

// What is going on -------------------------------------------------------------------

/** Above the list: why something is not in it, and what one can do. */
function Notes({
  found,
  listing,
  known,
  files,
}: {
  found: Found;
  listing: Listing;
  known: Known;
  files: FilesNear | undefined;
}) {
  const { text, only, results, missing, error } = found;
  const hasWords = typedWords(text).length > 0;
  const kind = KINDS.find(({ id }) => id === only);
  const shown = rowsOf(listing).length;
  const notes: ReactNode[] = [];
  if (missing === "offline")
    notes.push(
      "Goober's engine isn't running right now. You can find settings and names, but not what was said, threads or files. They come back by themselves once the engine runs again.",
    );
  if (missing === "failed") notes.push(explain(error));
  if (missing === "late") notes.push("Still looking.");
  if (results?.rebuilding)
    notes.push(
      "Goober is still making its search index, so something can be missing. This list completes itself.",
    );
  if (hasTooManyWords(text))
    notes.push(`Only the first ${MOST_WORDS} words count.`);
  if (text.trim() !== "" && !hasWords)
    notes.push("Type a letter or a number to look for something.");
  if (kind && listing.total > shown && shown >= MOST)
    notes.push(
      `These are the first ${shown} of ${listing.total.toLocaleString("en")}. ${hasWords ? "Add a word" : "Type a word"} to find the others.`,
    );
  if (only === "file" && files?.isReading)
    notes.push(`Reading which files ${marked(files.name)} has.`);
  if (only === "file" && files?.error !== undefined)
    notes.push(
      `Goober doesn't know which files ${marked(files.name)} has. ${explain(files.error)}`,
    );
  const isLookingFor =
    hasWords &&
    listing.total === 0 &&
    !missing &&
    !(only === "file" && files?.isReading);
  return (
    <>
      {notes.length > 0 && (
        <div className="search-notes">
          {notes.map((note, at) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: they have no other name.
            <p key={at}>{note}</p>
          ))}
        </div>
      )}
      {isLookingFor && (results || only === "setting") && (
        <div className="search-none">
          <p className="search-none-title">
            Nothing matches "<bdi>{text.trim()}</bdi>"
          </p>
          <p>
            {kind?.id === "file"
              ? `Try fewer words. ${whereFiles(files)}`
              : kind
                ? `Try All instead of just ${kind.label.toLowerCase()}, or fewer words.`
                : "Try fewer words, or how one of them begins."}
          </p>
        </div>
      )}
      {!hasWords && text.trim() === "" && kind && shown === 0 && (
        <div className="search-none">
          <p>{emptyOf(kind.id, known, files)}</p>
        </div>
      )}
    </>
  );
}

/** In which projects a file can be found. */
const whereFiles = (files: FilesNear | undefined): string =>
  files === undefined
    ? "Goober looks in projects that you have been in."
    : `Goober looks in ${marked(files.name)} first, then in other projects where you have searched.`;

function emptyOf(
  kind: Kind,
  { sessions }: Known,
  files: FilesNear | undefined,
): string {
  switch (kind) {
    case "message":
      return "Type a word that somebody said, you or an agent.";
    case "thread":
      return "Type a word from the name of a thread.";
    case "plan_document":
      return "Type a word from the title or the text of a plan.";
    case "file":
      return `Type a part of a file's name or folder. ${whereFiles(files)}`;
    case "session":
      return sessions.size > 0
        ? "There is no open session. Type a word to find a closed one."
        : "There are no sessions yet.";
    default:
      return `There are no ${KINDS.find(({ id }) => id === kind)?.label.toLowerCase()} yet.`;
  }
}

/** After the last key, or a screen reader would say every number on the way. */
const SETTLES = 400;

function Count({
  listing: { total, groups },
  only,
  isCurrent,
}: {
  listing: Listing;
  only: Kind | undefined;
  isCurrent: boolean;
}) {
  const one = KINDS.find(({ id }) => id === only)?.one ?? "result";
  const many =
    KINDS.find(({ id }) => id === only)?.label.toLowerCase() ?? "results";
  const hasRecent = groups.some(({ id }) => id === "recent");
  const now = hasRecent
    ? ""
    : total === 0
      ? `No ${many}.`
      : `${total.toLocaleString("en")} ${total === 1 ? one : many}.`;
  const [said, setSaid] = useState("");
  useEffect(() => {
    if (!isCurrent) return;
    const timer = setTimeout(() => setSaid(now), SETTLES);
    return () => clearTimeout(timer);
  }, [isCurrent, now]);
  return (
    <p className="unseen" role="status">
      {said}
    </p>
  );
}
