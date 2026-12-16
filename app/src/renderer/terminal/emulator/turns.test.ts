import { expect, test, vi } from "vitest";
import { PATIENCE_MS, takeTurn } from "./turns.ts";

test("one after the other, in the order they came, and nobody waits for ever", async () => {
  vi.useFakeTimers();
  const began: number[] = [];
  const turns = [0, 1, 2].map(async (which) => {
    const done = await takeTurn();
    began.push(which);
    return done;
  });
  const first = await (turns[0] as Promise<() => void>);
  await vi.advanceTimersByTimeAsync(PATIENCE_MS - 1);
  expect(began).toEqual([0]);
  first();
  await vi.advanceTimersByTimeAsync(0);
  expect(began).toEqual([0, 1]);
  // The second one never says that it is done.
  await vi.advanceTimersByTimeAsync(PATIENCE_MS - 1);
  expect(began).toEqual([0, 1]);
  await vi.advanceTimersByTimeAsync(1);
  expect(began).toEqual([0, 1, 2]);
  // Saying it late changes nothing.
  first();
  (await (turns[1] as Promise<() => void>))();
  expect(began).toEqual([0, 1, 2]);
});
