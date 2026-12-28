// The plan documents of a project, as the engine has them. The page of a plan, the
// list of everything in the project and an opened document read them from here.

import type {
  Page,
  PlanDocument,
  PlanDocumentState,
  PlanDocumentText,
  Project,
  Versioned,
} from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../../../preload/api.ts";
import { written } from "../../../../identifiers/names.tsx";
import { Asked } from "../../../../nav/data/asked.ts";
import { hasCode } from "../../../../nav/data/problems.ts";
import { unsent } from "../../../../nav/data/unsent.ts";
import { listen } from "../../../../nav/data/workspace.ts";
import { call, EngineError } from "../../../../shell/engine.ts";
import { type Copy, type Paper, Papers } from "./papers.ts";

/** Many events come with one deletion. */
const TOGETHER_MS = 30;

const canChange = (message: Delivery): boolean =>
  message.push === "event" &&
  /^document\.|^(session|project)\.purged$/.test(message.kind);

/** Null is for those that are in no plan. */
export type Plan = string | null;

// Those of a project ------------------------------------------------------------

/** All of them in this state, the oldest first. */
export type Shelf = readonly PlanDocument[];

const shelves = new Map<string, Asked<Shelf>>();
const nameOf = (project: Project["id"], state: PlanDocumentState): string =>
  `${state}/${project}`;

/** Those that are in use, or those in the archive. */
export function shelfOf(
  project_id: Project["id"],
  state: PlanDocumentState = "active",
): Asked<Shelf> {
  const name = nameOf(project_id, state);
  let shelf = shelves.get(name);
  if (shelf === undefined) {
    shelf = new Asked(
      async () => {
        const all: PlanDocument[] = [];
        let after: number | null = null;
        do {
          const found: Page<PlanDocument> = await call("docs.list", {
            project_id,
            scope: "all",
            state,
            ...(after === null ? {} : { after }),
          });
          all.push(...found.items);
          after = found.next;
        } while (after !== null);
        return all;
      },
      canChange,
      TOGETHER_MS,
    );
    shelves.set(name, shelf);
  }
  return shelf;
}

/** Undefined until they are known. */
export function useShelf(
  project: string,
  state: PlanDocumentState = "active",
): Shelf | undefined {
  const { watch, now } = shelfOf(project, state);
  return useSyncExternalStore(watch, now);
}

export const planIn = (shelf: Shelf, plan: Plan): Shelf =>
  shelf.filter(({ plan_session_id }) => plan_session_id === plan);

/** At once, so that the page has it before the keyboard goes on from there. */
export function putOnShelf(document: PlanDocument): void {
  for (const state of ["active", "archived"] as const) {
    const shelf = shelves.get(nameOf(document.project_id, state));
    const before = shelf?.now();
    if (shelf === undefined || before === undefined) continue;
    const isThere = before.some(({ id }) => id === document.id);
    const belongs = document.state === state;
    if (!isThere && !belongs) continue;
    if (!belongs) shelf.put(before.filter(({ id }) => id !== document.id));
    else if (isThere)
      shelf.put(before.map((it) => (it.id === document.id ? document : it)));
    else shelf.put([...before, document]);
  }
}

// One of them ---------------------------------------------------------------------

/** Undefined in it when it is gone for good. */
type Known = { seq: number; value: PlanDocumentText | undefined };

const texts = new Map<string, Asked<Known>>();

async function read(id: string): Promise<Known> {
  try {
    return await call("docs.get", { id });
  } catch (error) {
    if (!hasCode(error, "document_not_found")) throw error;
    return { seq: Number.MAX_SAFE_INTEGER, value: undefined };
  }
}

const newest = (before: Known | undefined, answer: Known): Known =>
  before !== undefined && before.seq > answer.seq ? before : answer;

function textOf(id: string): Asked<Known> {
  let text = texts.get(id);
  if (text === undefined) {
    const asked: Asked<Known> = new Asked(
      async () => newest(asked.now(), await read(id)),
      canChange,
      TOGETHER_MS,
    );
    text = asked;
    texts.set(id, text);
  }
  return text;
}

/** Undefined until it is known, and "gone" once it was deleted for good. */
export function useDocument(id: string): PlanDocumentText | "gone" | undefined {
  const { watch, now } = textOf(id);
  const known = useSyncExternalStore(watch, now);
  return known && (known.value ?? "gone");
}

/** As far as it is known. */
export const textNow = (id: string): PlanDocumentText | undefined =>
  textOf(id).now()?.value;

/** For what the user reads next, before that is on the screen. */
export async function readAnew(id: string): Promise<void> {
  const text = textOf(id);
  text.put(newest(text.now(), await read(id)));
}

/** What there is to write in: the text as somebody typed it. */
export const copyOf = ({
  version: { version, title, written_by },
  text,
  typed,
}: PlanDocumentText): Copy => ({
  version,
  title: written(title),
  text: typed ?? written(text),
  by: written_by,
});

// What the user writes --------------------------------------------------------------

const versionOf = ({ value }: Versioned<PlanDocument>): number => {
  putOnShelf(value);
  return value.version;
};

export const papers = new Papers(
  {
    async create(session_id, title, text) {
      const params = { session_id, title, text };
      const answer = await call("docs.create", params);
      const { id, written_by: by } = answer.value;
      return { id, version: versionOf(answer), title, text, by };
    },
    save: async (id, base_version, text) =>
      versionOf(await call("docs.save", { id, base_version, text })),
    rename: async (id, title) =>
      versionOf(await call("docs.rename", { id, title })),
    restore: async (id, version, base_version) =>
      versionOf(await call("docs.restore", { id, version, base_version })),
    async read(id) {
      const { value } = await read(id);
      return value && copyOf(value);
    },
    codeOf: (error) => (error instanceof EngineError ? error.code : undefined),
  },
  unsent,
);

window.addEventListener("pagehide", () => papers.goAway());
// What was there when the app was closed. Other windows have their own papers.
window.addEventListener("storage", ({ key }) => {
  if (key === null) papers.comeBack();
});

let hasBegun = false;
listen((message) => {
  if (message.push === "subscribed") {
    // The first time it is what a page before this one didn't get to save.
    if (hasBegun) papers.tryAgain();
    else papers.saveAll();
    hasBegun = true;
  }
  if (message.push !== "event") return;
  const { kind, entity_id: gone } = message;
  if (kind === "document.purged") papers.forget({ id: gone });
  if (kind === "session.purged") papers.forget({ plan: gone });
});

/** What is being written in this document, if the user is at it. */
export const usePaper = (id: string): Paper | undefined =>
  useSyncExternalStore(papers.watch, () => papers.of(id));

export const usePapers = (): readonly Paper[] =>
  useSyncExternalStore(papers.watch, papers.all);

/**
 * What others make of a document while the user writes in it. Also while its tab is
 * away, because the user's text is saved on top of the newest that was heard.
 */
const watched = new Map<string, () => void>();
function watchOthers(): void {
  const ids = new Set(papers.all().map(({ id }) => id));
  for (const [id, stop] of watched)
    if (!ids.has(id) && watched.delete(id)) stop();
  for (const id of ids) {
    if (id === undefined || watched.has(id)) continue;
    const { watch, now } = textOf(id);
    const look = () => {
      const text = now()?.value;
      if (text !== undefined) papers.heard(id, copyOf(text));
    };
    watched.set(id, watch(look));
    look();
  }
}
papers.watch(watchOthers);
watchOthers();

/** All documents of a plan are drawn anew only when one of them changes. */
export function useHere(
  project: string,
  plan: Plan,
  state: PlanDocumentState = "active",
): Shelf | undefined {
  const shelf = useShelf(project, state);
  return useMemo(() => shelf && planIn(shelf, plan), [shelf, plan]);
}
