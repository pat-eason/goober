import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Look, Turns } from "./look.ts";

/** Milliseconds that an answer takes. */
let takes = 0;
let refuses = false;
let asked = 0;
const ask = async () => {
  const number = ++asked;
  await new Promise((resolve) => setTimeout(resolve, takes));
  if (refuses) throw new Error("no");
  return number;
};
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);

beforeEach(() => {
  vi.useFakeTimers();
  takes = 10;
  refuses = false;
  asked = 0;
});
afterEach(() => vi.useRealTimers());

test("it asks when somebody looks, and only once for all of them", async () => {
  const look = new Look(ask);
  look.refresh();
  await pass(1_000);
  expect(asked).toBe(0);
  look.watch(() => {});
  look.watch(() => {});
  await pass(1_000);
  expect(asked).toBe(1);
  expect(look.seen()).toEqual({
    answer: 1,
    problem: undefined,
    isSlow: false,
  });
});

test("many changes at once are one question", async () => {
  const look = new Look(ask);
  look.watch(() => {});
  await pass(50);
  for (let change = 0; change < 40; change++) look.refresh();
  await pass(1_000);
  expect(asked).toBe(2);
});

test("a change while it asks is one more question after it", async () => {
  const look = new Look(ask);
  look.watch(() => {});
  look.refresh();
  look.refresh();
  await pass(1_000);
  expect(asked).toBe(2);
});

test("a large folder gets as long a rest as it needs for an answer", async () => {
  takes = 2_000;
  const look = new Look(ask);
  look.watch(() => {});
  await pass(2_000);
  look.refresh();
  await pass(1_900);
  expect(asked).toBe(1);
  await pass(200);
  expect(asked).toBe(2);
});

test("the last answer stays when there is no new one, and it says why", async () => {
  const look = new Look(ask);
  look.watch(() => {});
  await pass(50);
  refuses = true;
  look.again();
  await pass(50);
  expect(look.seen()).toMatchObject({ answer: 1, problem: expect.any(Error) });
  refuses = false;
  look.again();
  await pass(50);
  expect(look.seen()).toMatchObject({ answer: 3, problem: undefined });
});

test("whoever waits for long is told, so that nothing old looks new", async () => {
  takes = 3_000;
  const look = new Look(ask);
  look.watch(() => {});
  await pass(900);
  expect(look.seen().isSlow).toBe(false);
  await pass(200);
  expect(look.seen().isSlow).toBe(true);
  await pass(2_000);
  expect(look.seen()).toMatchObject({ answer: 1, isSlow: false });
});

test("nobody looks any more, so nothing is asked", async () => {
  const look = new Look(ask);
  const leave = look.watch(() => {});
  await pass(50);
  look.refresh();
  leave();
  await pass(1_000);
  expect(asked).toBe(1);
  // Whoever comes back gets something new.
  look.watch(() => {});
  await pass(50);
  expect(asked).toBe(2);
});

test("what nobody could find out in time is asked for again, a few times", async () => {
  let isBusy = true;
  const look = new Look(ask, () => isBusy);
  look.watch(() => {});
  await pass(1_900);
  expect(asked).toBe(1);
  await pass(200);
  expect(asked).toBe(2);
  // Each time later than before, and then no more.
  await pass(300_000);
  expect(asked).toBe(6);
  // Something changes, so it can be another matter by now.
  look.refresh();
  await pass(3_000);
  expect(asked).toBe(8);
  isBusy = false;
  await pass(300_000);
  expect(asked).toBe(9);
});

test("nobody waits for the rest of an answer that they don't look at", async () => {
  const look = new Look(ask, () => true);
  const leave = look.watch(() => {});
  await pass(50);
  leave();
  await pass(300_000);
  expect(asked).toBe(1);
  look.watch(() => {});
  await pass(50);
  expect(asked).toBe(2);
});

test("only so many go at once, and all of them go", async () => {
  const turns = new Turns(2);
  let [running, most, done] = [0, 0, 0];
  const job = async () => {
    most = Math.max(most, ++running);
    await new Promise((resolve) => setTimeout(resolve, 10));
    running--;
    done++;
    if (done === 3) throw new Error("no");
  };
  const all = Array.from({ length: 9 }, () => turns.take(job).catch(() => {}));
  await pass(1_000);
  await Promise.all(all);
  expect([most, done]).toEqual([2, 9]);
});
