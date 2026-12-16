// Terminals that open together do so one after the other.
//
// The first drawing of a terminal takes a while, because none of its characters
// has a picture yet. A browser shows nothing of a frame before all of it is
// done. So eight at once would show the first one only when the last is ready,
// or not, depending on which of them happen to be drawn in the same frame.

/** One that does not get there holds up the others for no longer than this. */
export const PATIENCE_MS = 250;

let last: Promise<void> = Promise.resolve();

/** Resolves when it is this one's turn, with what to call when it is done. */
export async function takeTurn(): Promise<() => void> {
  const before = last;
  const turn = Promise.withResolvers<void>();
  last = turn.promise;
  await before;
  const timer = setTimeout(turn.resolve, PATIENCE_MS);
  return () => {
    clearTimeout(timer);
    turn.resolve();
  };
}
