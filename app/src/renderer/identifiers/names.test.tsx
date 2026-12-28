import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { beginning, isNamesake, plainSession, SessionName } from "./names.tsx";

const titled = {
  title: { text: "Payment step", needs_marking: false },
  first_words: null,
};
const begun = { title: null, first_words: "Why is it \u202eempty?" };
const silent = { title: null, first_words: null };
const deleted = { title: "purged", first_words: null } as const;

const shown = (of: Parameters<typeof SessionName>[0]["of"]) =>
  renderToStaticMarkup(<SessionName of={of} />);

test("a session is called by its title, or else by how it began", () => {
  expect(shown(titled)).toBe(
    '<bdi class="name" title="Payment step">Payment step</bdi>',
  );
  // It is no title, so nobody has looked for hidden characters in it.
  expect(shown(begun)).toContain('<bdi class="name"');
  expect(shown(begun)).not.toContain("\u202e");
  expect(shown(begun)).toMatch(/>Why is it .+empty\?</);
  expect(shown(silent)).toContain(">Untitled session<");
  expect(shown(undefined)).toContain(">Untitled session<");
  expect(shown(deleted)).toContain(">Deleted name<");
});

test("in a sentence, what was said stands in quotes", () => {
  const quoted = (of: Parameters<typeof shown>[0]) =>
    renderToStaticMarkup(<SessionName of={of} quoted />);
  expect(quoted(titled)).toBe(shown(titled));
  expect(quoted(silent)).toBe(shown(silent));
  expect(quoted(begun)).toMatch(/^(&quot;|")<bdi .+<\/bdi>\1$/);
  expect(plainSession(titled)).toBe("\u2068Payment step\u2069");
  expect(plainSession(begun)).toMatch(/^"\u2068Why is it .+empty\?\u2069"$/);
  expect(plainSession(begun)).not.toContain("\u202e");
  expect(plainSession(silent)).toBe("Untitled session");
  expect(plainSession(silent, "this session")).toBe("this session");
  expect(plainSession(deleted, "this session")).toBe("Deleted name");
});

test("a session is called like its project only if both have that name", () => {
  const project = (text: string) => ({ name: { text } });
  expect(isNamesake(titled, project("Payment step"))).toBe(true);
  expect(isNamesake(titled, project("Payment"))).toBe(false);
  expect(isNamesake(titled, undefined)).toBe(false);
  // What was said in it is no name, and two without one are not the same.
  expect(isNamesake(begun, project(begun.first_words))).toBe(false);
  expect(isNamesake(silent, { name: null })).toBe(false);
  expect(isNamesake(deleted, { name: "purged" })).toBe(false);
});

test("only one without a title has a beginning to show in its place", () => {
  expect(beginning(titled)).toBe("");
  expect(beginning({ ...titled, first_words: "Why?" })).toBe("");
  expect(beginning(deleted)).toBe("");
  expect(beginning({ title: null, first_words: "Why?" })).toBe("Why?");
});
