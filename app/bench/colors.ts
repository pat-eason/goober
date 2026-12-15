// For one diagnostic run: the same load with few different colours.

const ESCAPE = 0x1b;
const DIGIT_0 = 0x30;
const isDigit = (byte: number) => byte >= DIGIT_0 && byte <= 0x39;
const PREFIX = [..."[38;2;"].map((char) => char.charCodeAt(0));

/**
 * Rewrites the numbers of `ESC [ 38 ; 2 ; r ; g ; b m` in place, so that each
 * is one of 8 values. Lengths do not change, so no byte moves and the parser
 * has as much to do as before. Keeps its place between calls.
 */
export function colorReducer(): (bytes: Uint8Array) => void {
  // -1: outside. Below PREFIX.length: matching it. From there: in the numbers.
  let state = -1;
  let first = true;
  return (bytes) => {
    for (let i = 0; i < bytes.length; i++) {
      const byte = bytes[i] as number;
      if (byte === ESCAPE) {
        state = 0;
      } else if (state >= PREFIX.length) {
        if (isDigit(byte)) {
          // The first digit becomes 1, 2 or 5 and the others 0.
          const digit = byte - DIGIT_0;
          bytes[i] = DIGIT_0 + (!first ? 0 : digit > 2 ? 5 : digit || 1);
          first = false;
        } else {
          if (byte !== 0x3b) state = -1;
          first = true;
        }
      } else if (state >= 0) {
        state = byte === PREFIX[state] ? state + 1 : -1;
        first = true;
      }
    }
  };
}
