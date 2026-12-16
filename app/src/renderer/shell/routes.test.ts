import { expect, test } from "vitest";
import { addressOf, parseRoute } from "./routes.ts";

test("an address leads to a screen and what it shows", () => {
  expect(parseRoute("")).toEqual({ screen: "", rest: [] });
  expect(parseRoute("#/")).toEqual({ screen: "", rest: [] });
  expect(parseRoute("#/home")).toEqual({ screen: "home", rest: [] });
  expect(parseRoute("#/settings/keys/")).toEqual({
    screen: "settings",
    rest: ["keys"],
  });
  expect(parseRoute("#/a/%E0%A4%A")).toEqual({
    screen: "a",
    rest: ["%E0%A4%A"],
  });
});

test("every address comes back as it was", () => {
  const rest = ["a/b", "ü %", "#"];
  expect(parseRoute(addressOf("files", ...rest))).toEqual({
    screen: "files",
    rest,
  });
});
