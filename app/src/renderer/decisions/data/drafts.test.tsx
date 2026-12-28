import type { Decision } from "@goober/protocol";
import { beforeEach, expect, test } from "vitest";
import {
  allDrafts,
  beginEdit,
  beginNew,
  hasUnsaved,
  keepDraft,
  newIn,
  toSend,
} from "./drafts.ts";

const decision = (id: string, question: string, plan: string | null) =>
  ({
    id,
    number: 3,
    revision: 7,
    question: { text: question },
    answers: ["Red", "Blue"].map((text, at) => ({
      position: at + 1,
      text: { text },
    })),
    plan_session_id: plan,
  }) as unknown as Decision;

beforeEach(() => {
  for (const [id] of [...allDrafts()]) keepDraft(id, undefined);
});

test("a new one has two empty answers, and only words count as unsaved", () => {
  beginNew("a-session");
  const id = newIn("a-session");
  expect(allDrafts().get(id)?.words).toEqual({
    question: "",
    answers: ["", ""],
  });
  expect(hasUnsaved("a-session")).toBe(false);
  keepDraft(id, {
    words: { question: "", answers: ["", "Blue"] },
    plan: "a-session",
  });
  expect(hasUnsaved("a-session")).toBe(true);
  expect(hasUnsaved("another")).toBe(false);
});

test("begun again it goes on with what is there", () => {
  beginNew("a-session");
  const id = newIn("a-session");
  const words = { question: "Which?", answers: ["", ""] };
  keepDraft(id, { words, plan: "a-session" });
  beginNew("a-session");
  expect(allDrafts().get(id)?.words).toEqual(words);
});

test("an edit knows what it began from, and is unsaved once it differs", () => {
  beginEdit(decision("d", "Which color?", "a-session"));
  const draft = allDrafts().get("d");
  expect(draft).toMatchObject({
    plan: "a-session",
    from: { number: 3, revision: 7 },
    words: { question: "Which color?", answers: ["Red", "Blue"] },
  });
  expect(hasUnsaved("a-session")).toBe(false);
  if (draft === undefined) throw new Error("no draft");
  keepDraft("d", {
    ...draft,
    words: { ...draft.words, question: "Which size?" },
  });
  expect(hasUnsaved("a-session")).toBe(true);
});

test("what is sent has no empty answers and no space around the words", () => {
  const words = { question: "  Which? ", answers: [" Red", "", "  ", "Blue "] };
  expect(toSend(words)).toEqual({
    question: "Which?",
    answers: ["Red", "Blue"],
  });
});
