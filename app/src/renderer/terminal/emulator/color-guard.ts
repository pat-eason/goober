// Keeps output with too many colours from breaking the WebGL renderer.
//
// The renderer keeps a picture of every character in every combination of
// colours and never drops one. Output that keeps inventing 24-bit colours
// makes it draw thousands of new pictures for each frame, take gigabytes, and
// in the end throw (see README.md in bench/shell). This sits in front of
// xterm.js. It leaves output alone until a pane has used too many combinations
// in a short time, then rounds its 24-bit colours until that is over.

/**
 * Combinations of text, background and underline colour that a pane may use in
 * one window of time before its colours are rounded.
 */
export const LIMIT = 1024;
export const WINDOW_MS = 1000;

/** Bits kept of each component: 8 is all of them, 3 leaves 512 colours. */
const EXACT = 8;
const FIRST_STEP = 3;
const LAST_STEP = 1;

/** A longer unfinished sequence is not waited for. No real one gets there. */
const MAX_SEQUENCE = 1024;

const ESC = 0x1b;
const BRACKET = 0x5b;
/** The other way to start a sequence, U+009B, is these two bytes. */
const C1_LEAD = 0xc2;
const C1_CSI = 0x9b;
const CAN = 0x18;
const SUB = 0x1a;
const DIGIT_0 = 0x30;
const DIGIT_9 = 0x39;
const COLON = 0x3a;
const SEMICOLON = 0x3b;
const FINAL_M = 0x6d;

/** Stands for any colour that is not 24-bit. */
const OTHER = -1;

const EMPTY = new Uint8Array(0);

/**
 * The numbers of the sequence being looked at, and where their digits are.
 * Arrays that are used again and again, because there are tens of thousands of
 * sequences in a second. xterm.js reads 32 numbers and 32 more after colons.
 */
const numbers = {
  count: 0,
  value: new Int32Array(64),
  start: new Int32Array(64),
  end: new Int32Array(64),
  /** 1 if it came after a colon, so it belongs to the number before it. */
  sub: new Uint8Array(64),
};

export class ColorGuard {
  /** How often it had to step in. */
  activations = 0;
  /** Most combinations seen in one window. Stops counting just over the limit. */
  mostStyles = 0;

  #bits = EXACT;
  #windowStart = Number.NEGATIVE_INFINITY;
  /** Combinations in this window, as the program sent them and as rounded. */
  readonly #seen = new Set<number>();
  readonly #rounded = new Set<number>();

  #text = OTHER;
  #background = OTHER;
  #underline = OTHER;
  /** The colours changed, and nothing was printed in them yet. */
  #changed = false;

  /** The start of a sequence that the last chunk ended in. */
  #pending: Uint8Array = EMPTY;
  /** How much of that was already passed on. */
  #passedOn = 0;

  get active(): boolean {
    return this.#bits !== EXACT;
  }

  /**
   * What to give to the terminal instead of `chunk`: the same bytes when
   * nothing has to change. May write into `chunk`. While active it can hold
   * back an unfinished sequence, which shows nothing yet anyway.
   */
  filter(chunk: Uint8Array, now: number): Uint8Array {
    this.#turnWindow(now);
    const passedOn = this.#passedOn;
    const bytes = this.#pending.length ? join(this.#pending, chunk) : chunk;
    this.#pending = EMPTY;
    this.#passedOn = 0;

    let end = bytes.length;
    let textFrom = 0;
    let at = findSequence(bytes, 0);
    while (at < bytes.length) {
      const body = at + 2;
      const last = findEnd(bytes, body);
      if (last < 0) {
        end = this.#keep(bytes, at, passedOn);
        break;
      }
      if (bytes[last] === FINAL_M) {
        // Colours count when something is printed in them.
        if (this.#changed && at > textFrom) this.#count();
        if (readNumbers(bytes, body, last))
          this.#followStyle(this.active && at >= passedOn ? bytes : undefined);
        textFrom = last + 1;
      }
      at = findSequence(bytes, last);
    }
    if (this.#changed && at > textFrom) this.#count();
    if (bytes === chunk && end === bytes.length) return chunk;
    return bytes.subarray(passedOn, end);
  }

  /** What was held back, for when no more output will come. */
  flush(): Uint8Array {
    const rest = this.#pending.subarray(this.#passedOn);
    this.#pending = EMPTY;
    this.#passedOn = 0;
    return rest;
  }

  /** Remember an unfinished sequence. Returns where to stop passing on. */
  #keep(bytes: Uint8Array, at: number, passedOn: number): number {
    if (bytes.length - at > MAX_SEQUENCE) return bytes.length;
    this.#pending = bytes.slice(at);
    // Control characters work in the middle of a sequence, so they cannot wait.
    if (this.active && at >= passedOn && !hasControl(bytes, at + 1)) return at;
    this.#passedOn = this.#pending.length;
    return bytes.length;
  }

  #turnWindow(now: number): void {
    const elapsed = now - this.#windowStart;
    if (elapsed < WINDOW_MS) return;
    // Half the limit, so that it does not switch back and forth.
    if (elapsed >= 2 * WINDOW_MS || this.#seen.size <= LIMIT / 2)
      this.#bits = EXACT;
    this.#seen.clear();
    this.#rounded.clear();
    this.#windowStart = now;
  }

  #count(): void {
    this.#changed = false;
    const text = this.#text;
    const background = this.#background;
    const underline = this.#underline;
    if (this.#seen.size <= LIMIT) {
      this.#seen.add(hash(text, background, underline));
      this.mostStyles = Math.max(this.mostStyles, this.#seen.size);
      if (this.#seen.size > LIMIT && !this.active) {
        this.activations += 1;
        this.#bits = FIRST_STEP;
        return;
      }
    }
    if (!this.active || this.#bits === LAST_STEP) return;
    // Rounded text and background colours can still make too many pairs.
    const bits = this.#bits;
    this.#rounded.add(
      hash(
        roundColor(text, bits),
        roundColor(background, bits),
        roundColor(underline, bits),
      ),
    );
    if (this.#rounded.size > LIMIT) {
      this.#bits -= 1;
      this.#rounded.clear();
    }
  }

  /** Follow the colours that `numbers` set, and round them in `bytes` if given. */
  #followStyle(bytes: Uint8Array | undefined): void {
    const { count, value, sub } = numbers;
    let text = this.#text;
    let background = this.#background;
    let underline = this.#underline;
    for (let i = 0; i < count; i++) {
      if (sub[i]) continue;
      const code = value[i] as number;
      if (code === 38 || code === 48 || code === 58) {
        const last = colorEnd(i);
        const isRgb = i + 1 < count && value[i + 1] === 2;
        const color = isRgb ? readColor(i + 2, last) : OTHER;
        if (code === 38) text = color;
        else if (code === 48) background = color;
        else underline = color;
        if (isRgb && bytes)
          for (let part = i + 2; part <= last; part++)
            roundInPlace(bytes, part, this.#bits);
        i = last;
      } else if (code === 0) {
        text = background = underline = OTHER;
      } else if (code === 39 || isPalette(code, 30)) {
        text = OTHER;
      } else if (code === 49 || isPalette(code, 40)) {
        background = OTHER;
      } else if (code === 59) {
        underline = OTHER;
      }
    }
    if (
      text === this.#text &&
      background === this.#background &&
      underline === this.#underline
    )
      return;
    this.#text = text;
    this.#background = background;
    this.#underline = underline;
    this.#changed =
      text !== OTHER || background !== OTHER || underline !== OTHER;
  }
}

/** The 8 colours from `first`, or the 8 bright ones that are 60 higher. */
const isPalette = (code: number, first: number) =>
  (code >= first && code < first + 8) ||
  (code >= first + 60 && code < first + 68);

/**
 * Where the next sequence starts. If the bytes end in what may be the first
 * half of a start, that, and otherwise the length.
 */
function findSequence(bytes: Uint8Array, from: number): number {
  const { length } = bytes;
  for (let i = from; i < length; i++) {
    const byte = bytes[i];
    if (byte !== ESC && byte !== C1_LEAD) continue;
    if (i + 1 === length) return i;
    if (bytes[i + 1] === (byte === ESC ? BRACKET : C1_CSI)) return i;
  }
  return length;
}

/**
 * Index of the byte that ends the sequence: its final byte, or one that breaks
 * it off and may start the next. -1 when the bytes end first.
 */
function findEnd(bytes: Uint8Array, from: number): number {
  for (let i = from; i < bytes.length; i++) {
    const byte = bytes[i] as number;
    if (byte >= 0x40 && byte !== 0x7f) return i;
    if (byte === ESC || byte === CAN || byte === SUB) return i;
  }
  return -1;
}

function hasControl(bytes: Uint8Array, from: number): boolean {
  for (let i = from; i < bytes.length; i++)
    if ((bytes[i] as number) < 0x20) return true;
  return false;
}

/** Fill `numbers`. False if there is anything else in the sequence. */
function readNumbers(bytes: Uint8Array, from: number, to: number): boolean {
  const { value, start, end, sub } = numbers;
  let at = 0;
  let current = 0;
  start[0] = from;
  end[0] = from;
  sub[0] = 0;
  for (let i = from; i < to; i++) {
    const byte = bytes[i] as number;
    if (byte >= DIGIT_0 && byte <= DIGIT_9) {
      // As xterm.js does it: no number is larger than this.
      current = Math.min(current * 10 + byte - DIGIT_0, 0x7fffffff);
      end[at] = i + 1;
    } else if (byte === COLON || byte === SEMICOLON) {
      value[at] = current;
      if (at + 1 === value.length) break;
      at += 1;
      current = 0;
      start[at] = i + 1;
      end[at] = i + 1;
      sub[at] = byte === COLON ? 1 : 0;
    } else if (byte >= 0x20 && byte !== 0x7f) {
      return false;
    }
  }
  value[at] = current;
  numbers.count = at + 1;
  return true;
}

/**
 * Index of the last number of the colour that starts with a 38, 48 or 58. The
 * rest is found as xterm.js does it: a number with colons ends the colour, and
 * otherwise the mode says how many follow.
 */
function colorEnd(at: number): number {
  const { count, value, sub } = numbers;
  let last = at + 1;
  if (last >= count) return at;
  if (!sub[last]) {
    const mode = value[last];
    const stop = last + (mode === 2 ? 3 : mode === 5 ? 1 : mode ? 4 : 5);
    while (last + 1 < count && last < stop && !sub[last + 1]) last += 1;
  }
  while (last + 1 < count && sub[last + 1]) last += 1;
  return last;
}

/**
 * The colour in the numbers from `first` to `last`. `38:2::r:g:b` has a colour
 * space first and `38:2:r:g:b` does not. Missing numbers are zero.
 */
function readColor(first: number, last: number): number {
  const { value } = numbers;
  const red = last - first + 1 > 3 ? first + 1 : first;
  let color = 0;
  for (let i = red; i < red + 3; i++)
    color = (color << 8) | (i <= last ? (value[i] as number) & 0xff : 0);
  return color;
}

/**
 * Round one component down to a step, with the brightest step at 255. Never
 * takes more digits than the number had, so no byte has to move.
 */
function roundComponent(value: number, bits: number): number {
  const index = value >> (EXACT - bits);
  return index === (1 << bits) - 1 ? 0xff : index << (EXACT - bits);
}

function roundColor(color: number, bits: number): number {
  if (color === OTHER) return OTHER;
  return (
    (roundComponent(color >> 16, bits) << 16) |
    (roundComponent((color >> 8) & 0xff, bits) << 8) |
    roundComponent(color & 0xff, bits)
  );
}

/** Write the rounded number over the digits, with zeros in front. */
function roundInPlace(bytes: Uint8Array, at: number, bits: number): void {
  let left = roundComponent((numbers.value[at] as number) & 0xff, bits);
  const start = numbers.start[at] as number;
  for (let i = (numbers.end[at] as number) - 1; i >= start; i--) {
    const byte = bytes[i] as number;
    // A control character can be between the digits.
    if (byte < DIGIT_0 || byte > DIGIT_9) continue;
    bytes[i] = DIGIT_0 + (left % 10);
    left = Math.floor(left / 10);
  }
}

/** One number for three colours. Combinations that share one count once. */
function hash(text: number, background: number, underline: number): number {
  let value = Math.imul(text + 1, 0x9e3779b1);
  value = Math.imul(value ^ (value >>> 15) ^ (background + 1), 0x85ebca77);
  return Math.imul(value ^ (value >>> 13) ^ (underline + 1), 0xc2b2ae3d);
}

function join(a: Uint8Array, b: Uint8Array): Uint8Array {
  const both = new Uint8Array(a.length + b.length);
  both.set(a);
  both.set(b, a.length);
  return both;
}
