import { Terminal } from "@xterm/xterm";
import { expect, test } from "vitest";
import { silence } from "./silence.ts";

/** What a terminal sends for `output`, and what its title was set to. */
async function replies(output: string | Uint8Array, silent = true) {
  const term = new Terminal({ allowProposedApi: true });
  const sent: string[] = [];
  const titles: string[] = [];
  term.onData((data) => sent.push(data));
  term.onBinary((data) => sent.push(data));
  term.onTitleChange((title) => titles.push(title));
  if (silent) silence(term.parser);
  await new Promise<void>((resolve) => term.write(output, resolve));
  const line = term.buffer.active.getLine(0)?.translateToString(true);
  term.dispose();
  return { sent: sent.join(""), titles, line };
}

const ESC = "\x1b";
const QUESTIONS: [string, string][] = [
  ["DA1", `${ESC}[c`],
  ["DA1 with a number", `${ESC}[0c`],
  ["DA2", `${ESC}[>c`],
  ["DA3", `${ESC}[=c`],
  ["DECID", `${ESC}Z`],
  ["XTVERSION", `${ESC}[>q`],
  ["DSR", `${ESC}[5n`],
  ["CPR", `${ESC}[6n`],
  ["DECXCPR", `${ESC}[?6n`],
  ["DECRQM", `${ESC}[4$p`],
  ["DECRQM for a private mode", `${ESC}[?2004$p`],
  ["DECRQSS", `${ESC}P$qm${ESC}\\`],
  ["XTGETTCAP", `${ESC}P+q544e${ESC}\\`],
  ["kitty keyboard", `${ESC}[?u`],
  ["size of the window", `${ESC}[14t`],
  ["size of a cell", `${ESC}[16t`],
  ["size in cells", `${ESC}[18t`],
  ["title", `${ESC}[21t`],
  ["a palette colour", `${ESC}]4;1;?\x07`],
  ["several palette colours", `${ESC}]4;1;?;2;?${ESC}\\`],
  ["the text colour", `${ESC}]10;?\x07`],
  ["the text and background colours", `${ESC}]10;?;?\x07`],
  ["the background colour", `${ESC}]11;?\x07`],
  ["the cursor colour", `${ESC}]12;?\x07`],
  ["the clipboard", `${ESC}]52;c;?\x07`],
];

test.each(QUESTIONS)("no answer to %s", async (_, question) => {
  expect(await replies(`${question}ok`)).toMatchObject({
    sent: "",
    line: "ok",
  });
});

test("without this xterm.js answers, so the test above means something", async () => {
  const all = QUESTIONS.map(([, question]) => question).join("");
  const { sent } = await replies(all, false);
  expect(sent.split(ESC).length).toBeGreaterThan(8);
});

test("no answer to any sequence at all", async () => {
  // Every final byte with every mark before it, and a few numbers.
  const all: string[] = [];
  for (const prefix of ["", "?", ">", "=", "<", "!"])
    for (const between of ["", " ", "$", '"', "'", "*", "+", "!"])
      for (let final = 0x40; final < 0x7f; final++)
        for (const numbers of ["", "0", "5", "6", "14", "16", "18", "21"])
          all.push(
            `${ESC}[${prefix}${numbers}${between}${String.fromCharCode(final)}`,
          );
  for (let code = 0; code < 200; code++)
    for (const data of ["?", "1;?", "c;?", ""])
      all.push(`${ESC}]${code};${data}\x07`);
  for (const start of ["$q", "+q", "=s", ""])
    for (const data of ["m", "r", " q", '"p', "544e"])
      all.push(`${ESC}P${start}${data}${ESC}\\`);
  for (let final = 0x30; final < 0x7f; final++)
    if (!"PX]^_[".includes(String.fromCharCode(final)))
      all.push(`${ESC}${String.fromCharCode(final)}`);
  expect((await replies(all.join(""))).sent).toBe("");
  expect((await replies(all.join(""), false)).sent).not.toBe("");
});

test("drawing still works: colours, modes and titles", async () => {
  const term = new Terminal({ allowProposedApi: true });
  silence(term.parser);
  const titles: string[] = [];
  term.onTitleChange((title) => titles.push(title));
  await new Promise<void>((resolve) =>
    term.write(`${ESC}]0;a title\x07${ESC}[?2004h${ESC}[31mred`, resolve),
  );
  expect(titles).toEqual(["a title"]);
  expect(term.modes.bracketedPasteMode).toBe(true);
  const cell = term.buffer.active.getLine(0)?.getCell(0);
  expect(cell?.getFgColor()).toBe(1);
});

test("a program cannot keep redefining colours", () => {
  const handlers = new Map<number, (data: string) => boolean>();
  const none = () => ({ dispose() {} });
  let time = 0;
  silence(
    {
      registerCsiHandler: none,
      registerDcsHandler: none,
      registerEscHandler: none,
      registerOscHandler: (
        code: number,
        handler: (data: string) => boolean,
      ) => {
        handlers.set(code, handler);
        return none();
      },
    } as never,
    () => time,
  );
  const passed = () => {
    let count = 0;
    for (let i = 0; i < 1000; i++)
      if (handlers.get(4)?.(`1;#0000${i % 10}0`) === false) count += 1;
    return count;
  };
  expect(passed()).toBe(64);
  expect(passed()).toBe(0);
  time += 1000;
  expect(passed()).toBe(64);
});
