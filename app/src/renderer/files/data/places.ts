// How far down each row of a text is, with things between the rows that are as high
// as they are, such as comments. The rows themselves are all of the same height.

/** Where something goes between the rows. */
export interface Placed {
  /** The row above it. -1 for the top. */
  after: number;
  /** The rows that it is about, where these are what they were. */
  about: readonly [first: number, last: number] | undefined;
}

export interface Gap {
  key: string;
  /** The row above it. -1 when there is none. */
  after: number;
  height: number;
}

export class Places {
  /** Of one row, in pixels. */
  readonly row: number;
  /** Of everything. */
  readonly height: number;
  readonly #count: number;
  readonly #gaps: readonly Gap[];
  /** How high the gaps before each of them are together, and at the end all. */
  readonly #sums: number[] = [0];
  readonly #tops = new Map<string, number>();

  /** `gaps` from the top down. */
  constructor(row: number, count: number, gaps: readonly Gap[] = []) {
    this.row = row;
    this.#count = count;
    this.#gaps = gaps;
    let sum = 0;
    for (const { key, after, height } of gaps) {
      this.#tops.set(key, (after + 1) * row + sum);
      sum += height;
      this.#sums.push(sum);
    }
    this.height = count * row + sum;
  }

  topOf(at: number): number {
    const above = this.#first(({ after }) => after >= at);
    return at * this.row + this.#sum(above);
  }

  /** Of what lies between two rows. */
  topOfGap(key: string): number | undefined {
    return this.#tops.get(key);
  }

  /**
   * The row that is this far down. For something between two rows it is the one
   * above that, and below the last one it is their number.
   */
  at(top: number): number {
    if (this.row === 0) return 0;
    const below = this.#first(
      ({ after }, at) => (after + 1) * this.row + this.#sum(at + 1) > top,
    );
    const at = Math.floor((top - this.#sum(below)) / this.row);
    const most = this.#gaps[below]?.after ?? this.#count;
    return Math.max(0, Math.min(at, most));
  }

  /** The first row of which nothing is above this. */
  firstBelow(top: number): number {
    const at = this.at(top);
    return this.topOf(at) >= top ? at : at + 1;
  }

  /** What lies between the rows from one to another one, which isn't included. */
  gapsIn(from: number, to: number): readonly Gap[] {
    return this.#gaps.slice(
      this.#first(({ after }) => after >= from),
      this.#first(({ after }) => after >= to),
    );
  }

  readonly #sum = (count: number): number => this.#sums[count] ?? 0;

  /** The first gap of which this is so. It has to be so of all after it as well. */
  #first(isSo: (gap: Gap, at: number) => boolean): number {
    let [from, to] = [0, this.#gaps.length];
    while (from < to) {
      const middle = (from + to) >> 1;
      const gap = this.#gaps[middle];
      if (gap !== undefined && isSo(gap, middle)) to = middle;
      else from = middle + 1;
    }
    return from;
  }
}
