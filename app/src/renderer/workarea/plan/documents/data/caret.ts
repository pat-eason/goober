// Where the caret is once somebody else has changed the text around it.

/** The place in `now` that has the same words around it as `at` had in `before`. */
export function movedWith(before: string, now: string, at: number): number {
  const shorter = Math.min(before.length, now.length);
  let start = 0;
  while (start < shorter && before[start] === now[start]) start += 1;
  if (at <= start) return at;
  let end = 0;
  while (
    end < shorter - start &&
    before[before.length - 1 - end] === now[now.length - 1 - end]
  )
    end += 1;
  if (at >= before.length - end) return at + now.length - before.length;
  // It was in the middle of what is another text now.
  return Math.min(at, now.length - end);
}
