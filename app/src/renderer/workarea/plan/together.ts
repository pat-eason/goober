import type { Watched } from "./parts.ts";

/**
 * Several answers as one, which is there once all of them are. It is another
 * object only when one of them is.
 */
export function together<T>(all: readonly Watched<T>[]): Watched<readonly T[]> {
  let last: readonly T[] | undefined;
  return {
    watch(changed) {
      const stops = all.map(({ watch }) => watch(changed));
      return () => {
        for (const stop of stops) stop();
      };
    },
    now() {
      const now = all.flatMap((it) => it.now() ?? []);
      if (now.length < all.length) return undefined;
      if (last === undefined || now.some((it, at) => it !== last?.[at]))
        last = now;
      return last;
    },
  };
}
