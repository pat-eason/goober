// How far one session is on its way to a coding tool: which preview is on the
// page, and what came of starting it. This knows nothing of the page.
//
// - The page says what it wants to be shown, and the engine answers with all that
//   a build would start with. Only the answer to the last wish counts.
// - A preview is good once and for a while. Whatever ends it, another one is asked
//   for by itself. That starts nothing: only `start` does, and only with what the
//   user was shown.
// - If the new one says something else than the last one, `news` has the last one,
//   so that the page can say what is different.
// - The connection can go between a click and its answer. Then nobody knows
//   whether there is a build, until the engine is back and is asked for it.
// - A tool that is open in the folder can get the text in the place of a new one.
//   That is a click of its own, `send`, and it goes to the run that is shown and to no
//   other. While it waits for that one there is nothing here to start: see sends.ts.

import type {
  BriefSource,
  CodingRun,
  HandoffConfirmed,
  HandoffDecisions,
  HandoffPart,
  HandoffPreview,
  HandoffPreviewed,
  HandoffSend,
  HandoffTask,
  HandoffTasks,
  PreviewHandoff,
  SentHandoff,
  StartHandoff,
} from "@goober/protocol";

/** What a preview is asked for, beside the session. */
export interface Wish {
  /** The message that the text is from. The engine is not told. */
  from?: string | undefined;
  thread?: string | undefined;
  tool?: string | undefined;
  /** A plan document in the place of the text, always in its newest version. */
  document?: string | undefined;
  /** Nothing but spaces is the same as none. */
  text?: string | undefined;
  tasks: HandoffTasks;
}

export type Stage =
  /** Nothing is asked for: nobody has come yet, or the user is writing. */
  | { is: "idle" }
  | { is: "asking" }
  /** What is shown can be started, unless a build works there already. */
  | { is: "ready" }
  | { is: "open_tasks"; open: readonly HandoffTask[] }
  /** There can be no preview, so nothing can be started. */
  | { is: "refused"; code: string }
  | { is: "starting"; isSend: boolean }
  /** The answer to the start was lost, and the engine is not back yet. */
  | { is: "lost"; isSend: boolean }
  | {
      is: "started";
      run: CodingRun;
      /** Undefined when the answer that had them was lost. */
      since: HandoffDecisions | undefined;
      /** When a run that was open already got it. Undefined for one that began with it. */
      sentAt?: number | undefined;
    };

export type News = {
  /** Whether the user has pressed Start. */
  tried: boolean;
  /** They wanted to send it to a tool that was open. */
  isSend?: boolean | undefined;
} & (
  | {
      is: "changed";
      /** What the engine says is different. Empty when it can't say. */
      parts: readonly HandoffPart[];
      before: HandoffPreview;
    }
  /** So many open tasks were not in what was shown, so they come first now. */
  | { is: "added"; tasks: number }
  | { is: "failed"; code: string }
  /** The connection was lost in between, and there is no build. */
  | { is: "lost" }
);

export interface HandoffState {
  stage: Stage;
  /** The preview that came last. It stays while another one is asked for. */
  shown: HandoffPreview | undefined;
  /** Until the next start, or until the user wants to see something else. */
  news: News | undefined;
}

/** What this needs of the rest of the app. */
export interface HandoffEngine {
  preview(wish: PreviewHandoff): Promise<{ value: HandoffPreviewed }>;
  confirm(start: StartHandoff): Promise<{ value: HandoffConfirmed }>;
  /** The builds that this session has now, from the engine itself. */
  runs(session: string): Promise<readonly CodingRun[]>;
  /** What was sent from its plan, the same way. */
  sends(session: string): Promise<readonly HandoffSend[]>;
}

/** What became of a click, and what was there before it. */
interface Sought {
  isSend: boolean;
  /** The ids of the builds, or those of the sends. */
  before: ReadonlySet<string>;
}

const NOTHING: HandoffState = {
  stage: { is: "idle" },
  shown: undefined,
  news: undefined,
};

const codeOf = (error: unknown): string =>
  (error as { code?: string } | undefined)?.code ?? "internal";

/** The preview was not used, so what is shown is as good as before. */
const STILL_GOOD: ReadonlySet<string> = new Set([
  "no_click",
  "too_many_requests",
  "size_out_of_range",
]);

/**
 * What the user has said of the tasks doesn't count any more: one of them is another
 * one, it was used for a start that failed, it took too long, or the engine has
 * started anew.
 */
const TASKS_OVER: ReadonlySet<string> = new Set([
  "tasks_changed",
  "preview_over",
  "confirmation_not_found",
  "confirmation_other_session",
]);

/** The page has what is different in the tasks, which says more than the code. */
export const isAboutTasks = (code: string): boolean => TASKS_OVER.has(code);

/** It is asked again by itself once there is a connection. */
const NO_ANSWER: ReadonlySet<string> = new Set([
  "not_connected",
  "connection_lost",
]);

/** So long before the end of a preview another one is asked for. */
const BEFORE_END = 15_000;

/** So often it is asked for what changes while the engine looks at it. */
const STALE_LIMIT = 3;

/**
 * What the user reads of a preview. Two that are alike in this are the same. What the
 * tools in the folder do is not in it: when the way there is another one, the text is
 * still the one that they have read, and only the bar is different.
 */
export const contentOf = ({
  text,
  tool,
  folder,
  tasks_left_out,
  document,
}: HandoffPreview): string =>
  JSON.stringify([
    text,
    document && [
      document.document.id,
      document.document.version,
      document.document.marks,
      document.since,
    ],
    tool.id,
    tool.version,
    folder.path,
    folder.branch,
    tasks_left_out.map(({ task_id }) => task_id),
  ]);

const isAlike = (a: HandoffPreview, b: HandoffPreview): boolean =>
  contentOf(a) === contentOf(b);

/**
 * What the user has changed themselves is no news to them. Where it would start is
 * nothing that they say on this page, so that is all that can be different.
 */
function elsewhere(
  { folder }: HandoffPreview,
  next: HandoffPreview,
): HandoffPreview | undefined {
  const { path, branch } = next.folder;
  return folder.path === path && folder.branch === branch
    ? undefined
    : { ...next, folder };
}

export class Handoff {
  /** Whether somebody could be looking. Without that nothing is asked again. */
  isSeen: () => boolean = () => true;
  /** What the user said of the tasks is good for nothing now. Nobody keeps it. */
  tasksOver: () => void = () => undefined;
  /** A tool that was open has it now, or gets it when it has finished. */
  wasSent: (sent: Omit<HandoffSend, "text">, text: string) => void = () =>
    undefined;
  readonly #session: string;
  readonly #engine: HandoffEngine;
  readonly #listeners = new Set<() => void>();
  #state: HandoffState = NOTHING;
  #wish: Wish | undefined;
  /** What was wished for when `shown` came. */
  #shownFor: Wish | undefined;
  /** Goes up with each question. An answer counts for the last one only. */
  #round = 0;
  #end: ReturnType<typeof setTimeout> | undefined;
  #endsAt = 0;
  #askedAt = 0;
  /** What is shown may not be true any more, and nobody has looked since. */
  #isOld = false;
  /** An answer is on its way. */
  #isAsking = false;
  /** How often in a row the answer was old when it came. */
  #stale = 0;
  #sought: Sought = { isSend: false, before: new Set() };

  constructor(session: string, engine: HandoffEngine) {
    this.#session = session;
    this.#engine = engine;
  }

  readonly state = (): HandoffState => this.#state;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** The user wants to see this. Asks for it, unless it is what they see. */
  want(wish: Wish): void {
    if (this.#isBusy()) return;
    const isSame = JSON.stringify(wish) === JSON.stringify(this.#wish);
    const { is } = this.#state.stage;
    // Whoever comes back to a refusal has maybe done something about it.
    if (isSame && is !== "idle" && is !== "refused") return;
    this.#wish = isSame ? this.#wish : wish;
    this.#set({ news: undefined });
    void this.#ask(false);
  }

  /** The user is changing it, so nothing of it can be started. */
  rest(): void {
    if (this.#isBusy() || this.#state.stage.is === "idle") return;
    this.#round += 1;
    clearTimeout(this.#end);
    this.#set({ stage: { is: "idle" }, news: undefined });
  }

  /** The user wants to know once more. */
  look(): void {
    if (this.#hasAnswer()) void this.#ask(this.#state.stage.is !== "refused");
  }

  /**
   * Something may be different from what is shown. With `after`, only if that is
   * older than so many milliseconds. Nobody is asked before somebody looks.
   */
  changed(after = 0): void {
    if (Date.now() - this.#askedAt < after) return;
    this.#isOld = true;
    this.lookIfOld();
  }

  /** Somebody may be here again. The page stays as it is until it is different. */
  lookIfOld(): void {
    if (this.#isOld && this.isSeen() && this.#hasAnswer()) void this.#ask(true);
  }

  /**
   * Something was deleted for good, and it can be in what is shown. What a tool
   * was started with stays, unless it was this message.
   */
  forget(message?: string): void {
    const isFrom = message !== undefined && this.#wish?.from === message;
    const isBusy = this.#isBusy();
    if (isBusy && !isFrom) return;
    this.#set({ shown: undefined, news: undefined });
    if (isBusy) return;
    this.#round += 1;
    clearTimeout(this.#end);
    this.#set({ stage: { is: "idle" } });
    if (isFrom) this.#wish = undefined;
    else if (this.isSeen()) void this.#ask(false);
  }

  /** The user has seen that it was started. The next build begins anew. */
  leave(): void {
    if (this.#state.stage.is !== "started") return;
    this.#wish = undefined;
    this.#shownFor = undefined;
    this.#set(NOTHING);
  }

  /** A connection is there again. Previews can have gone with the last engine. */
  connected(): void {
    const { is } = this.#state.stage;
    if (is === "lost") void this.#find();
    else if (is === "asking" || this.#hasAnswer())
      void this.#ask(is === "open_tasks");
  }

  /**
   * Start what is shown and nothing else. `before` are the builds that are there.
   * Resolves to the run when there is one. Everything else is in `state`.
   */
  async start(
    size: { cols: number; rows: number },
    before: Iterable<string>,
  ): Promise<CodingRun | undefined> {
    if (this.#state.shown?.running) return undefined;
    const sought = { isSend: false, before: new Set(before) };
    const answer = await this.#confirm(size, sought);
    return answer?.outcome === "started" ? answer.run : undefined;
  }

  /**
   * Send what is shown to the tool that is shown as open, and to no other. `before` is
   * what was sent already. Resolves once that has it, or once it waits for it.
   */
  async send(
    size: { cols: number; rows: number },
    before: Iterable<string>,
  ): Promise<SentHandoff | undefined> {
    const open = this.#state.shown?.open;
    if (!open?.can_send) return undefined;
    const sought = { isSend: true, before: new Set(before) };
    const to = { ...size, send_to: open.run.id };
    const answer = await this.#confirm(to, sought);
    return answer?.outcome === "sent" ? answer : undefined;
  }

  async #confirm(
    how: Omit<StartHandoff, "preview_id">,
    sought: Sought,
  ): Promise<HandoffConfirmed | undefined> {
    const { stage, shown } = this.#state;
    if (stage.is !== "ready" || !shown) return undefined;
    const { isSend } = sought;
    // An answer that is on its way would take the page away from under this. If
    // nothing comes of the start, somebody has to ask again.
    this.#round += 1;
    this.#isOld = this.#isAsking;
    this.#isAsking = false;
    clearTimeout(this.#end);
    this.#sought = sought;
    this.#set({ stage: { is: "starting", isSend }, news: undefined });
    try {
      const { value } = await this.#engine.confirm({
        preview_id: shown.preview_id,
        ...how,
      });
      this.#confirmed(value, shown, isSend);
      return value;
    } catch (error) {
      this.#failed(codeOf(error), isSend);
      return undefined;
    }
  }

  #confirmed(
    answer: HandoffConfirmed,
    before: HandoffPreview,
    isSend: boolean,
  ): void {
    if (answer.outcome === "started") {
      const { run, decisions_since: since } = answer;
      this.#set({ stage: { is: "started", run, since } });
      return;
    }
    if (answer.outcome === "sent") {
      const { send, run, decisions_since: since } = answer;
      this.#sent({ send, run, plan_changed: false }, since);
      return;
    }
    if (answer.outcome === "changed") {
      const { what: parts } = answer;
      this.#set({
        news: { is: "changed", tried: true, isSend, parts, before },
      });
    }
    // The next preview says it as well, and takes a moment.
    if (answer.outcome === "build_in_progress") {
      const { run, placements } = answer;
      const running = { run, placements };
      this.#set({ shown: { ...before, running, open: null } });
    }
    void this.#ask(false);
  }

  /** While it waits it is not here any more. Whoever takes it back begins again. */
  #sent(
    sent: Omit<HandoffSend, "text">,
    since: HandoffDecisions | undefined,
  ): void {
    const { shown } = this.#state;
    const { state, sent_at: sentAt, created_at } = sent.send;
    this.wasSent(sent, shown?.text ?? "");
    if (state === "sent") {
      const at = sentAt ?? created_at;
      const stage: Stage = { is: "started", run: sent.run, since, sentAt: at };
      this.#set({ stage });
      return;
    }
    this.#wish = undefined;
    this.#shownFor = undefined;
    this.#set(NOTHING);
  }

  #failed(code: string, isSend: boolean): void {
    if (code === "connection_lost") {
      this.#set({ stage: { is: "lost", isSend } });
      return;
    }
    const news: News = { is: "failed", tried: true, isSend, code };
    if (STILL_GOOD.has(code)) {
      this.#set({ stage: { is: "ready" }, news });
      this.#waitForEnd();
      this.lookIfOld();
      return;
    }
    this.#set({ news });
    void this.#ask(false);
  }

  /** Whether the click whose answer was lost has come to anything. */
  async #find(): Promise<void> {
    const round = ++this.#round;
    const { isSend, before } = this.#sought;
    try {
      const found = isSend
        ? (await this.#engine.sends(this.#session)).find(
            ({ send }) =>
              !before.has(send.id) && send.state !== "returned_to_draft",
          )
        : (await this.#engine.runs(this.#session)).find(
            ({ id }) => !before.has(id),
          );
      if (round !== this.#round) return;
      if (found !== undefined) {
        if ("send" in found) this.#sent(found, undefined);
        else
          this.#set({ stage: { is: "started", run: found, since: undefined } });
        return;
      }
    } catch {
      // The connection has gone again, and the next one asks as well.
      return;
    }
    this.#set({ news: { is: "lost", tried: true, isSend } });
    void this.#ask(false);
  }

  /** `quietly`: what is there can be started until there is another one. */
  async #ask(quietly: boolean): Promise<void> {
    const wish = this.#wish;
    if (wish === undefined) return;
    const round = ++this.#round;
    this.#isOld = false;
    this.#isAsking = true;
    this.#askedAt = Date.now();
    if (!quietly) {
      clearTimeout(this.#end);
      this.#set({ stage: { is: "asking" } });
    }
    const { thread, tool, document, text, tasks } = wish;
    const hasText = text !== undefined && text.trim() !== "";
    const source: BriefSource | undefined =
      document !== undefined
        ? { kind: "document", id: document }
        : hasText
          ? { kind: "text", text }
          : undefined;
    try {
      const { value } = await this.#engine.preview({
        session_id: this.#session,
        ...(thread !== undefined && { thread_id: thread }),
        ...(tool !== undefined && { tool }),
        ...(source && { brief_source: source }),
        tasks,
      });
      if (round !== this.#round) return;
      this.#isAsking = false;
      this.#stale = 0;
      if (value.outcome === "preview") this.#put(value, wish);
      else this.#putTasks(value.open, wish);
    } catch (error) {
      if (round !== this.#round) return;
      this.#isAsking = false;
      const code = codeOf(error);
      // Whoever says that there is a connection asks again.
      if (NO_ANSWER.has(code)) this.#stop({ is: "asking" });
      // Something was changed while the tool was looked for.
      else if (code === "preview_stale" && ++this.#stale < STALE_LIMIT)
        void this.#ask(false);
      else {
        this.#stale = 0;
        if (tasks.kind !== "none" && TASKS_OVER.has(code))
          this.#backToTasks(wish);
        else this.#stop({ is: "refused", code });
      }
    }
  }

  /** The open tasks come first again. The page keeps saying what came of a click. */
  #backToTasks(wish: Wish): void {
    const next: Wish = { ...wish, tasks: { kind: "none" } };
    if (this.#shownFor === wish) this.#shownFor = next;
    this.#wish = next;
    this.tasksOver();
    void this.#ask(false);
  }

  #stop(stage: Stage): void {
    clearTimeout(this.#end);
    this.#set({ stage });
  }

  #put(next: HandoffPreview, wish: Wish): void {
    const { shown: before } = this.#state;
    const isSame = before !== undefined && isAlike(before, next);
    const isWish = this.#shownFor === wish;
    this.#shownFor = wish;
    // The tasks that were added are not open any more.
    const old = this.#state.news?.is === "added" ? undefined : this.#state.news;
    const was =
      before && !isSame && (isWish ? before : elsewhere(before, next));
    const news: News | undefined =
      old === undefined && was
        ? { is: "changed", tried: false, parts: [], before: was }
        : old;
    // Somebody has changed it back. After a click the user has to know all the
    // same why nothing was started.
    const isBack =
      news?.is === "changed" && !news.tried && isAlike(news.before, next);
    this.#set({
      stage: { is: "ready" },
      // How many changes wait in a document is no part of what is sent, and what the
      // tools in the folder do neither.
      shown: isSame
        ? {
            ...before,
            preview_id: next.preview_id,
            document: next.document,
            running: next.running,
            open: next.open,
          }
        : next,
      news: isBack ? undefined : news,
    });
    this.#endsAt = Date.now() + next.expires_in_ms;
    this.#waitForEnd();
  }

  #putTasks(open: readonly HandoffTask[], wish: Wish): void {
    const { shown, news } = this.#state;
    // Why nothing was started is still to be told.
    const isTold = news?.is === "failed" || news?.is === "lost";
    // Without this the user would not know why the page is another one now.
    if (shown !== undefined && this.#shownFor === wish && !isTold) {
      const known = new Set(
        [...shown.tasks, ...shown.tasks_left_out].map(({ task_id }) => task_id),
      );
      const tasks = open.filter(({ task_id }) => !known.has(task_id)).length;
      const tried = news?.tried === true;
      this.#set({ news: { is: "added", tried, tasks } });
    }
    this.#stop({ is: "open_tasks", open });
  }

  #waitForEnd(): void {
    clearTimeout(this.#end);
    const left = Math.max(0, this.#endsAt - Date.now() - BEFORE_END);
    this.#end = setTimeout(() => this.changed(), left);
  }

  #hasAnswer(): boolean {
    const { is } = this.#state.stage;
    return is === "ready" || is === "refused" || is === "open_tasks";
  }

  #isBusy(): boolean {
    const { is } = this.#state.stage;
    return is === "starting" || is === "lost" || is === "started";
  }

  #set(change: Partial<HandoffState>): void {
    this.#state = { ...this.#state, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}
