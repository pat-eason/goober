// The open tasks of a plan on their way to one coding tool: what the user is
// shown of them, how much of it was on the screen, and what they have left out.
// This knows nothing of the page.
//
// - The engine makes a review, which never changes. Whatever is different is
//   another review, with a new id and with what has changed since the last one.
// - Only what was on the screen can be confirmed. What the user has read stays
//   read as long as the task says the same.
// - Confirming starts nothing. What comes of it is an id, which is good for one
//   build with this tool.

import type {
  ConfirmTasks,
  LeaveOutTask,
  ReviewedTask,
  ReviewTasks,
  TaskReview,
  TasksConfirmed,
} from "@goober/protocol";

export interface CheckState {
  /** Undefined until there is one. The last one stays while another is made. */
  review: TaskReview | undefined;
  /** As `keyOf` has them: those that were on the screen to their last line. */
  seen: ReadonlySet<string>;
  busy: boolean;
  /** Why there is no review, or why nothing was confirmed. */
  code: string | undefined;
  /** What came while the user was at it. Their own next step ends it. */
  news: CheckNews | undefined;
}

export interface CheckNews {
  /**
   * - `meanwhile`: something has changed while the user was reading.
   * - `too_late`: they have pressed Confirm, and that did nothing.
   * - `over`: what they had confirmed doesn't count any more.
   */
  is: "meanwhile" | "too_late" | "over";
  /** What the user was shown before. It can say the same as the one now. */
  before: TaskReview;
}

/** What this needs of the rest of the app. */
export interface CheckEngine {
  review(params: ReviewTasks): Promise<{ value: TaskReview }>;
  leaveOut(params: LeaveOutTask): Promise<{ value: TaskReview }>;
  confirm(params: ConfirmTasks): Promise<{ value: TasksConfirmed }>;
}

const NOTHING: CheckState = {
  review: undefined,
  seen: new Set(),
  busy: false,
  code: undefined,
  news: undefined,
};

const codeOf = (error: unknown): string =>
  (error as { code?: string } | undefined)?.code ?? "internal";

/** The review was over, and another one says the same. */
const OVER: ReadonlySet<string> = new Set([
  "preview_over",
  "preview_stale",
  "tasks_changed",
]);

/** So long before the end of a review another one is asked for. */
const BEFORE_END = 15_000;

/** A task in what it says now. In another version it was not read yet. */
export const keyOf = ({ task: { id, revision } }: ReviewedTask): string =>
  `${id} ${revision}`;

/**
 * What is new in this task: since what the page says is different, or else since
 * the last build. Without a build before this one each of them is as new as the
 * others, and there is no use in saying so.
 */
export function markOf(
  { task: { id, revision }, since_last: since }: ReviewedTask,
  { review, news }: CheckState,
): "new" | "changed" | undefined {
  if (news !== undefined) {
    const { tasks, left_out } = news.before;
    const before = [...tasks.map(({ task }) => task), ...left_out].find(
      (each) => each.id === id,
    );
    if (before === undefined) return "new";
    if (before.revision !== revision) return "changed";
  }
  const hasEarlier = review?.tasks.some((each) => each.since_last !== "new");
  return hasEarlier && since !== "same" ? since : undefined;
}

/** Whether all that would be confirmed was on the screen. */
export const isAllSeen = ({ review, seen }: CheckState): boolean =>
  review?.tasks.every((each) => seen.has(keyOf(each))) ?? false;

/** All that a review says of the tasks. */
const contentOf = ({ tasks, left_out }: TaskReview): string =>
  JSON.stringify([
    tasks.map((each) => [keyOf(each), each.after_not_in_build]),
    left_out.map(({ id, revision }) => [id, revision]),
  ]);

export class Check {
  readonly #place: Pick<ReviewTasks, "project_id" | "session_id">;
  readonly #engine: CheckEngine;
  readonly #listeners = new Set<() => void>();
  #state: CheckState = NOTHING;
  #tool: string | undefined;
  #round = 0;
  #end: ReturnType<typeof setTimeout> | undefined;
  /** What the user has said yes to. It can be another one than what came since. */
  #confirmed: TaskReview | undefined;
  /** The same, once it counts for nothing any more. */
  #over: TaskReview | undefined;

  constructor(
    place: Pick<ReviewTasks, "project_id" | "session_id">,
    engine: CheckEngine,
  ) {
    this.#place = place;
    this.#engine = engine;
  }

  readonly state = (): CheckState => this.#state;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** Show them as they are for this tool. */
  async look(tool: string): Promise<void> {
    if (tool !== this.#tool) {
      this.#set({ review: undefined, code: undefined });
      this.#over = undefined;
    }
    this.#tool = tool;
    const before = this.#over;
    this.#over = undefined;
    this.#confirmed = undefined;
    this.#set({ news: before && { is: "over", before } });
    await this.#look(tool);
  }

  /**
   * What was confirmed doesn't count any more. The next look says what is different
   * since, or that nothing is.
   */
  isOver(): void {
    this.#over = this.#confirmed;
    this.#confirmed = undefined;
  }

  #look(tool: string): Promise<boolean> {
    return this.#ask(() =>
      this.#engine.review({ ...this.#place, tool }).then(({ value }) => value),
    );
  }

  /** The page is gone. Nothing is asked again until it is back. */
  rest(): void {
    clearTimeout(this.#end);
  }

  /** Something may be different from what is shown. */
  changed(): void {
    const { review: before } = this.#state;
    if (this.#tool === undefined || before === undefined) return;
    const wasRead = isAllSeen(this.#state);
    void this.#look(this.#tool).then((isNew) => {
      const { review: now, news } = this.#state;
      if (!isNew || !now || contentOf(now) === contentOf(before)) return;
      // As long as it was not read, what is different counts from where it began.
      // That nothing came of a click stays until the next one.
      if (!news || (wasRead && news.is === "meanwhile"))
        this.#set({ news: { is: "meanwhile", before } });
    });
  }

  /** All of it was on the screen, to its last line. */
  noteSeen(key: string): void {
    if (this.#state.seen.has(key)) return;
    this.#set({ seen: new Set([...this.#state.seen, key]) });
  }

  /** "Not this time", and back. */
  async leaveOut(task: string, isOut: boolean): Promise<void> {
    const { review, busy } = this.#state;
    if (review === undefined || busy) return;
    const params = {
      review_id: review.review_id,
      task_id: task,
      leave_out: isOut,
    };
    this.#set({ news: undefined });
    await this.#ask(() =>
      this.#engine.leaveOut(params).then(({ value }) => value),
    );
  }

  /** Resolves to the id that a build can be started with. */
  async confirm(): Promise<string | undefined> {
    const { review, busy } = this.#state;
    if (review === undefined || busy || !isAllSeen(this.#state))
      return undefined;
    let id: string | undefined;
    const isOver = () =>
      this.#set({
        news: { is: "too_late", before: this.#state.news?.before ?? review },
      });
    await this.#ask(async () => {
      const { value } = await this.#engine.confirm({
        review_id: review.review_id,
        items_seen: review.tasks.map(({ task }) => task.id),
      });
      if (value.outcome === "tasks_changed") {
        isOver();
        return value;
      }
      id = value.confirmation_id;
      this.#confirmed = review;
      this.#set({ news: undefined });
      return undefined;
    }, isOver);
    return id;
  }

  /**
   * Undefined from `job` is for when there is nothing else to show. Resolves to
   * whether it brought a review, and nobody has asked for another one since.
   */
  async #ask(
    job: () => Promise<TaskReview | undefined>,
    /** The review was good for nothing any more, and there will be another. */
    isOver?: () => void,
  ): Promise<boolean> {
    const round = ++this.#round;
    clearTimeout(this.#end);
    this.#set({ busy: true });
    try {
      const review = await job();
      if (round !== this.#round) return false;
      this.#set({ busy: false, code: undefined, ...(review && { review }) });
      if (review === undefined) return false;
      const left = Math.max(0, review.expires_in_ms - BEFORE_END);
      this.#end = setTimeout(() => this.changed(), left);
      return true;
    } catch (error) {
      if (round !== this.#round) return false;
      const code = codeOf(error);
      this.#set({ busy: false, code });
      if (OVER.has(code)) {
        isOver?.();
        this.changed();
      }
      return false;
    }
  }

  #set(change: Partial<CheckState>): void {
    this.#state = { ...this.#state, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}
