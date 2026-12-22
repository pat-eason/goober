// Who a message is for, by the rules that the engine has for it. The engine
// decides, in crates/goober-chat/src/mentions.rs and burst.rs. This says it
// beforehand, while the user is still writing. e2e/chat.spec.ts asks both the
// same questions.

/** An agent that can be mentioned. */
export interface Member {
  id: string;
  /** Without the `@`. */
  handle: string;
}

/** An `@` that can begin a mention: not within a word, and not escaped. */
const NO_START = /[\p{Alphabetic}\p{N}_\-.+/\\@]$/u;
const WORD = /^[\p{Alphabetic}\p{N}]/u;
const HANDLE = /[A-Za-z0-9_-]*/y;

/**
 * The handle that begins at the `@` at `at`, or undefined. It can have dashes
 * at its end that belong to the text.
 */
export function handleAt(text: string, at: number): string | undefined {
  // Enough for one character that is made of two halves.
  if (NO_START.test(text.slice(Math.max(0, at - 2), at))) return undefined;
  HANDLE.lastIndex = at + 1;
  const name = HANDLE.exec(text)?.[0] ?? "";
  if (name === "") return undefined;
  // `@scope/package` and `@example.com` are none, `@kim.` is one.
  const rest = text.slice(at + 1 + name.length, at + 4 + name.length);
  if (/^[/@]/.test(rest) || WORD.test(rest)) return undefined;
  if (rest.startsWith(".") && WORD.test(rest.slice(1))) return undefined;
  return name;
}

const is = (member: Member, name: string) =>
  member.handle.toLowerCase() === name.toLowerCase();

export const memberNamed = <M extends Member>(
  name: string,
  members: readonly M[],
): M | undefined =>
  members.find((member) => is(member, name)) ??
  members.find((member) => is(member, name.replace(/[-_]+$/, "")));

/** Each once, in the order in which they are first mentioned outside of code. */
export function mentions<M extends Member>(
  text: string,
  members: readonly M[],
): M[] {
  const found: M[] = [];
  let fence: { mark: string; length: number } | undefined;
  let prose = "";
  const collect = () => {
    for (const member of mentionedIn(prose, members))
      if (!found.includes(member)) found.push(member);
    prose = "";
  };
  for (const line of text.split(/[\n\r]/)) {
    const mark = /^[\s>]*(`{3,}|~{3,})(.*)$/su.exec(line);
    const [, run = "", info = ""] = mark ?? [];
    const character = run.charAt(0);
    if (fence) {
      const closes = character === fence.mark && run.length >= fence.length;
      if (closes && info.trim() === "") fence = undefined;
    } else if (mark && (character === "~" || !info.includes("`"))) {
      fence = { mark: character, length: run.length };
    } else {
      prose += `${line}\n`;
    }
    // Code within a line can go over its end, but not into the next paragraph.
    if (fence || line.trim() === "") collect();
  }
  collect();
  return found;
}

/**
 * Those of `others` who are mentioned, and are not asked, because they are not
 * among `members`. A handle at the very end that can still become another one is
 * being written, so it is nobody's yet.
 */
export function outsiders<M extends Member>(
  text: string,
  members: readonly Member[],
  others: readonly M[],
): M[] {
  const part = /@([A-Za-z0-9_-]+)$/.exec(text)?.[1]?.toLowerCase();
  const isPart = ({ handle }: Member) =>
    part !== undefined &&
    handle.length > part.length &&
    handle.toLowerCase().startsWith(part);
  const isBeingWritten = [...members, ...others].some(isPart);
  return mentions(text, others).filter(
    (each) => !(isBeingWritten && part && is(each, part)),
  );
}

function* mentionedIn<M extends Member>(
  text: string,
  members: readonly M[],
): Generator<M> {
  /** Lengths that nothing closes, so that nobody looks for them again. */
  const unclosed = new Set<number>();
  const runs = /`+|@/g;
  for (let next = runs.exec(text); next; next = runs.exec(text)) {
    const { 0: each, index } = next;
    if (each === "@") {
      const name = handleAt(text, index);
      if (name === undefined) continue;
      runs.lastIndex = index + 1 + name.length;
      const member = memberNamed(name, members);
      if (member) yield member;
    } else if (!unclosed.has(each.length)) {
      const end = closing(text, runs.lastIndex, each.length);
      if (end === undefined) unclosed.add(each.length);
      else runs.lastIndex = end;
    }
  }
}

/** Where the code ends that a run of so many backticks has begun. */
export function closing(
  text: string,
  from: number,
  length: number,
): number | undefined {
  const runs = /`+/g;
  runs.lastIndex = from;
  for (let next = runs.exec(text); next; next = runs.exec(text))
    if (next[0].length === length) return runs.lastIndex;
  return undefined;
}

/** A reply that has ended. Null when it has no text. */
export interface Reply {
  agent: string;
  text: string | null;
}

const MOST_HOPS = 4;
const MOST_TURNS = 2;

/**
 * Who answers a message, in this order, when these replies have been begun so
 * far. The last of them may not have ended, and then its text is null.
 */
export function stillToAnswer<M extends Member>(
  message: string,
  members: readonly M[],
  lead: M | undefined,
  replies: readonly Reply[] = [],
): M[] {
  const asked = mentions(message, members);
  const due = asked.length > 0 ? asked : lead ? [lead] : [];
  const turns = new Map<string, number>();
  let hops = 0;
  for (const { agent, text } of replies) {
    if (due[0]?.id === agent) due.shift();
    turns.set(agent, (turns.get(agent) ?? 0) + 1);
    for (const next of mentions(text ?? "", members)) {
      if (next.id === agent || due.includes(next)) continue;
      if ((turns.get(next.id) ?? 0) >= MOST_TURNS || hops >= MOST_HOPS)
        continue;
      hops++;
      due.push(next);
    }
  }
  return due;
}
