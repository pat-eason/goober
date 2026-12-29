import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { BACK, Look, Turns } from "./look.ts";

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

test("what is known since the question stays, whatever the answer says", async () => {
  const look = new Look(ask);
  look.change((answer) => answer + 100);
  look.watch(() => {});
  await pass(50);
  expect(look.seen().answer).toBe(1);
  look.again();
  look.change((answer) => answer + 100);
  look.change((answer) => answer * 2);
  expect(look.seen().answer).toBe(202);
  await pass(50);
  expect(look.seen().answer).toBe(204);
  // The next question is from after it.
  look.again();
  await pass(50);
  expect(look.seen().answer).toBe(3);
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

describe("making sure that no change got lost", () => {
  const OLD = 20_000;

  test("only of an answer that is old, and only while somebody looks", async () => {
    const look = new Look(ask);
    look.makeSure(OLD);
    await pass(50);
    expect(asked).toBe(0);
    const leave = look.watch(() => {});
    await pass(50);
    look.makeSure(OLD);
    await pass(OLD - 100);
    look.makeSure(OLD);
    await pass(50);
    expect(asked).toBe(1);
    await pass(100);
    look.makeSure(OLD);
    // Twice at once is once.
    look.makeSure(OLD);
    await pass(50);
    expect(look.seen().answer).toBe(2);
    leave();
    await pass(OLD * 2);
    look.makeSure(OLD);
    await pass(50);
    expect(asked).toBe(2);
  });

  test("nobody hears that it takes long, or that it failed once", async () => {
    const look = new Look(ask);
    look.watch(() => {});
    await pass(50);
    await pass(OLD);
    takes = 3_000;
    refuses = true;
    look.makeSure(OLD);
    await pass(2_000);
    expect(look.seen().isSlow).toBe(false);
    await pass(1_050);
    expect(asked).toBe(2);
    expect(look.seen()).toEqual({
      answer: 1,
      problem: undefined,
      isSlow: false,
    });
    refuses = false;
    takes = 10;
    await pass(4_000);
    expect(asked).toBe(3);
    expect(look.seen()).toMatchObject({ answer: 3, problem: undefined });
  });

  test("what is wrong and stays wrong is said", async () => {
    const look = new Look(ask);
    look.watch(() => {});
    await pass(50 + OLD);
    refuses = true;
    look.makeSure(OLD);
    await pass(1_000);
    expect(asked).toBe(3);
    expect(look.seen()).toMatchObject({
      answer: 1,
      problem: expect.any(Error),
    });
  });

  test("what was gone can be back, without anybody saying so", async () => {
    refuses = true;
    const look = new Look(ask);
    look.watch(() => {});
    await pass(50);
    expect(look.seen().problem).toBeDefined();
    await pass(OLD);
    look.makeSure(OLD);
    await pass(1_000);
    // It isn't back, and that is known without asking twice.
    expect(asked).toBe(2);
    expect(look.seen().problem).toBeDefined();
    refuses = false;
    await pass(OLD);
    look.makeSure(OLD);
    await pass(50);
    expect(look.seen()).toEqual({
      answer: 3,
      problem: undefined,
      isSlow: false,
    });
  });

  test("an answer that takes long is asked for less often", async () => {
    takes = 3_000;
    const look = new Look(ask);
    look.watch(() => {});
    await pass(3_000);
    await pass(59_000);
    look.makeSure(OLD);
    await pass(500);
    expect(asked).toBe(1);
    await pass(1_000);
    look.makeSure(OLD);
    await pass(3_000);
    expect(look.seen().answer).toBe(2);
  });

  test("sooner for somebody who comes back, but not all the time", async () => {
    takes = 3_000;
    const look = new Look(ask);
    look.watch(() => {});
    await pass(3_000);
    await pass(5_900);
    look.makeSure(1_000, BACK);
    await pass(50);
    expect(look.seen().answer).toBe(1);
    expect(asked).toBe(1);
    await pass(100);
    look.makeSure(1_000, BACK);
    await pass(3_000);
    expect(look.seen().answer).toBe(2);
  });

  test("less than what is there doesn't take its place", async () => {
    const look = new Look(ask, (answer) => answer === 2);
    look.watch(() => {});
    await pass(50 + OLD);
    look.makeSure(OLD);
    await pass(50);
    expect(asked).toBe(2);
    expect(look.seen().answer).toBe(1);
  });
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

describe("a part of an answer", () => {
  /** What was asked for, and how long each of them takes. */
  let log: string[] = [];
  let pauses = { all: 10, part: 10 };
  let isOpen = false;
  const wait = async (what: "all" | "part") => {
    log.push(what);
    await new Promise((resolve) => setTimeout(resolve, pauses[what]));
    if (refuses) throw new Error("no");
  };
  const lookAt = () =>
    new Look(
      async () => {
        await wait("all");
        return "all";
      },
      () => isOpen,
      async (answer) => {
        await wait("part");
        return `${answer} part`;
      },
    );
  const asked = () => log.splice(0);

  beforeEach(() => {
    log = [];
    pauses = { all: 10, part: 10 };
    isOpen = false;
  });

  test("is asked for alone, and once for many changes", async () => {
    const look = lookAt();
    look.watch(() => {});
    await pass(50);
    for (let change = 0; change < 40; change++) look.refresh("part");
    await pass(1_000);
    expect(asked()).toEqual(["all", "part"]);
    expect(look.seen().answer).toBe("all part");
  });

  test("is in every new answer, so it isn't asked for beside it", async () => {
    const look = lookAt();
    look.refresh("part");
    look.watch(() => {});
    await pass(50);
    expect(asked()).toEqual(["all"]);
    look.refresh("part");
    look.refresh();
    look.refresh("part");
    await pass(1_000);
    expect(asked()).toEqual(["all"]);
    // Whether this one had the change nobody knows.
    look.refresh();
    await pass(105);
    look.refresh("part");
    await pass(1_000);
    expect(asked()).toEqual(["all", "part"]);
  });

  test("is asked for when somebody comes back", async () => {
    const look = lookAt();
    look.watch(() => {})();
    await pass(50);
    look.refresh("part");
    await pass(1_000);
    expect(asked()).toEqual(["all"]);
    look.watch(() => {});
    await pass(50);
    expect(asked()).toEqual(["part"]);
  });

  test("doesn't wait for the rest that all of it needs, and doesn't take it", async () => {
    pauses.all = 2_000;
    const look = lookAt();
    look.watch(() => {});
    await pass(2_050);
    look.refresh("part");
    await pass(150);
    expect(asked()).toEqual(["all", "part"]);
    look.refresh("part");
    look.refresh();
    await pass(1_900);
    expect(asked()).toEqual([]);
    await pass(200);
    expect(asked()).toEqual(["all"]);
  });

  test("says nothing about a problem with the rest", async () => {
    const look = lookAt();
    look.watch(() => {});
    await pass(50);
    refuses = true;
    look.again();
    await pass(50);
    refuses = false;
    look.refresh("part");
    await pass(200);
    expect(asked()).toEqual(["all", "all", "part"]);
    expect(look.seen()).toMatchObject({
      answer: "all part",
      problem: expect.any(Error),
    });
  });

  test("leaves open what was open, so all of it is asked for again", async () => {
    isOpen = true;
    const look = lookAt();
    look.watch(() => {});
    await pass(1_000);
    look.refresh("part");
    await pass(1_000);
    expect(asked()).toEqual(["all", "part"]);
    isOpen = false;
    await pass(300_000);
    expect(asked()).toEqual(["all"]);
  });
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
