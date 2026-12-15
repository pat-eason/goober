// The five programs whose screens must survive a restart of the app. Written
// by hand. `print` is typed into `echo`, which prints it back unchanged.

export interface Program {
  name: string;
  program: string[];
  print?: string;
}

const ESC = "\x1b";
/** A combining accent, which takes no cell of its own. */
const ACUTE = String.fromCodePoint(0x301);
const at = (row: number, col: number) => `${ESC}[${row};${col}H`;

/** Every attribute, the three ways to name a colour, wide text and tabs. */
const styles = [
  ...[1, 2, 3, 4, 7, 8, 9].map((n) => `${ESC}[${n}mattribute ${n}${ESC}[0m `),
  "\r\n",
  ...Array.from({ length: 8 }, (_, i) => `${ESC}[3${i};4${7 - i}m ansi ${i} `),
  ...Array.from(
    { length: 8 },
    (_, i) => `${ESC}[9${i};10${7 - i}m bright ${i} `,
  ),
  `${ESC}[0m\r\n`,
  ...[16, 88, 196, 240].map((n) => `${ESC}[38;5;${n};48;5;${255 - n}m p${n} `),
  `${ESC}[38;2;1;2;3;48;2;250;128;7m rgb ${ESC}[0m\r\n`,
  `wide: 漢字かな 한국어, combined: e${ACUTE} a${ACUTE}\r\n`,
  "\ttab\tstops\there\r\n",
  `${ESC}[44merase to the end of a coloured line${ESC}[K${ESC}[0m\r\n`,
  `insert and delete: abcdef${ESC}[4D${ESC}[2P${ESC}[1@X\r\n`,
  `${"wrapped ".repeat(20)}\r\n`,
].join("");

/** A full-screen editor: other buffer, borders, a scrolled region, no cursor. */
const fullScreen = [
  `${ESC}[?1049h${ESC}[2J${ESC}[?25l`,
  `${at(1, 1)}${ESC}[7m${" file.txt".padEnd(120)}${ESC}[0m`,
  `${at(2, 1)}${ESC}(0l${"q".repeat(118)}k${ESC}(B`,
  ...Array.from({ length: 35 }, (_, i) => `${at(i + 3, 1)}${ESC}(0x${ESC}(B`),
  ...Array.from({ length: 35 }, (_, i) => `${at(i + 3, 120)}${ESC}(0x${ESC}(B`),
  `${at(38, 1)}${ESC}(0m${"q".repeat(118)}j${ESC}(B`,
  `${ESC}[5;30r${at(30, 1)}`,
  ...Array.from({ length: 40 }, (_, i) => `\r\n${ESC}[3${i % 8}m line ${i}`),
  `${ESC}[0m${ESC}[r${at(10, 10)}${ESC}[3L${at(20, 10)}${ESC}[2M`,
  `${at(40, 1)}${ESC}[44;97m-- INSERT --${ESC}[K${ESC}[0m${at(12, 14)}`,
].join("");

export const programs: Program[] = [
  { name: "quiet_after_2000_lines", program: ["idle-fill", "--lines=2000"] },
  { name: "repaints_every_second", program: ["redraw", "--fps=1"] },
  { name: "ended_after_3_mb", program: ["flood", "--mb=3"] },
  { name: "styles_and_wide_text", program: ["echo"], print: styles },
  { name: "full_screen_editor", program: ["echo"], print: fullScreen },
];
