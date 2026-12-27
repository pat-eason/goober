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
 * Whether the user has checked tasks of this plan before. Without that each of
 * them is as new as the others, and there is no use in saying so.
 */
export const hasEarlier = ({ tasks, left_out }: TaskReview): boolean =>
  left_out.length > 0 ||
  tasks.some(({ since_last, seen }) => since_last !== "new" || seen);

/** Whether all that would be confirmed was on the screen. */
export const isAllSeen = ({ review, seen }: CheckState): boolean =>
  review?.tasks.every((each) => seen.has(keyOf(each))) ?? false;

export class Check {
  readonly #place: Pick<ReviewTasks, "project_id" | "session_id">;
  readonly #engine: CheckEngine;
  readonly #listeners = new Set<() => void>();
  #state: CheckState = NOTHING;
  #tool: string | undefined;
  #round = 0;
  #end: ReturnType<typeof setTimeout> | undefined;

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
    if (tool !== this.#tool) this.#set({ review: undefined, code: undefined });
    this.#tool = tool;
    await this.#ask(() =>
      this.#engine.review({ ...this.#place, tool }).then(({ value }) => value),
    );
  }

  /** The page is gone. Nothing is asked again until it is back. */
  rest(): void {
    clearTimeout(this.#end);
  }

  /** Something may be different from what is shown. */
  changed(): void {
    if (this.#tool !== undefined && this.#state.review !== undefined)
      void this.look(this.#tool);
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
    await this.#ask(async () => {
      const { value } = await this.#engine.confirm({
        review_id: review.review_id,
        items_seen: review.tasks.map(({ task }) => task.id),
      });
      if (value.outcome === "tasks_changed") return value;
      id = value.confirmation_id;
      return undefined;
    });
    return id;
  }

  /** Undefined from `job` is for when there is nothing else to show. */
  async #ask(job: () => Promise<TaskReview | undefined>): Promise<void> {
    const round = ++this.#round;
    clearTimeout(this.#end);
    this.#set({ busy: true });
    try {
      const review = await job();
      if (round !== this.#round) return;
      this.#set({ busy: false, code: undefined, ...(review && { review }) });
      if (review === undefined) return;
      const left = Math.max(0, review.expires_in_ms - BEFORE_END);
      this.#end = setTimeout(() => this.changed(), left);
    } catch (error) {
      if (round !== this.#round) return;
      const code = codeOf(error);
      this.#set({ busy: false, code });
      if (OVER.has(code)) this.changed();
    }
  }

  #set(change: Partial<CheckState>): void {
    this.#state = { ...this.#state, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}
