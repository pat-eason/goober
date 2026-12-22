import { expect, test, vi } from "vitest";

const asked: string[] = [];
let settle = () => {};

vi.mock("../../nav/data/workspace.ts", () => ({
  listen: () => () => {},
  placesSettled: (project: string) => {
    asked.push(`settled ${project}`);
    return new Promise<void>((done) => {
      settle = done;
    });
  },
}));
vi.mock("../../shell/engine.ts", () => ({
  call: async (method: string) => {
    asked.push(method);
    return { seq: 7, value: { tasks: [], suggestions: [] } };
  },
}));

const { change } = await import("./lists.ts");

test("a command waits for what the page shows already, and then for the list", async () => {
  let isDone = false;
  const command = async () => {
    asked.push("tasks.add");
    return { seq: 7, value: "the task" };
  };
  const done = change("p1", command).then((value) => {
    isDone = true;
    return value;
  });

  // The session was opened again a moment ago, and the engine hasn't done it yet.
  await new Promise((pass) => setTimeout(pass));
  expect(asked).toEqual(["settled p1"]);
  expect(isDone).toBe(false);

  settle();
  expect(await done).toBe("the task");
  expect(asked.slice(0, 3)).toEqual(["settled p1", "tasks.add", "tasks.list"]);
});
