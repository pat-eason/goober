// The characters of the assistant, 16 by 16 pixels each. A letter is what a pixel is
// painted with: k outline, b body, s shade, h shine, l light, c cloth, n nose. The body
// has the color that the user has chosen, and shade and shine come from that. Eyes and
// mouth are drawn on top, and say how it is doing.

export const CHARACTERS = [
  "peanut",
  "station_cat",
  "night_owl",
  "engine",
  "robot",
] as const;
export type CharacterName = (typeof CHARACTERS)[number];

export const MOODS = [
  "awake",
  "blink",
  "think",
  "look",
  "happy",
  "asleep",
] as const;
export type Mood = (typeof MOODS)[number];

/** How many pixels it is high and wide. Drawn in whole multiples of that. */
export const PIXELS = 16;

type Pixel = readonly [x: number, y: number];

interface Drawing {
  rows: string;
  /** The upper pixel of each eye. */
  eyes: readonly Pixel[];
  mouth: readonly Pixel[];
}

const DRAWINGS: Record<CharacterName, Drawing> = {
  // With the cap of a conductor.
  peanut: {
    rows: `
.....kkkkk......
...kkccccckk....
...kccclccck....
...kkkkkkkkkkk..
....kkkkkkkkkkk.
...khbbbbbbk....
...khbbbbbbsk...
...kbbbbbbbsk...
...kbbbbbbbsk...
....kbbbbbsk....
...khbbsbbbsk...
..khbbbbbbsbsk..
..kbbsbbbbbbsk..
..kbbbbbsbbbsk..
...ksbbbbbssk...
....kkkkkkkk....`,
    eyes: [
      [5, 6],
      [9, 6],
    ],
    mouth: [[7, 8]],
  },
  station_cat: {
    rows: `
..kk........kk..
..kbk......kbk..
..kbbkkkkkkbbk..
..khbbbbbbbbsk..
..kbbbbbbbbbsk..
..kbbbbbbbbbsk..
..kbbbbbbbbbsk..
..kbbbblnbbbsk..
..ksbbllllbbsk..
...kkbbbbbbkk...
...kccccccck..k.
...kbblllbbk.kbk
...kbblllbbkkkbk
...kbblllbbbbbk.
...kbkbbbkbskk..
...kkkkkkkkkk...`,
    eyes: [
      [5, 5],
      [10, 5],
    ],
    mouth: [],
  },
  night_owl: {
    rows: `
..kk........kk..
..kbkkkkkkkkbk..
..kbbbbbbbbbbk..
.khllllbbllllsk.
.kbllllbbllllsk.
.kbllllnnllllsk.
.kbbllbnnbllbsk.
..kbbbbbbbbbsk..
.kkbbllllllbskk.
.kskblbllblbksk.
.kskbllbbllbksk.
.kskblbllblbksk.
.kkkbllllllbkkk.
...ksbbbbbbsk...
....knnkknnk....
.....kk..kk.....`,
    eyes: [
      [4, 4],
      [11, 4],
    ],
    mouth: [],
  },
  engine: {
    rows: `
.....kkkkk......
.....kcccck.....
......kcck......
....kkkcckkk....
...khbbbbbbsk...
..khbbbbbbbbsk..
..kbbbbbbbbbsk..
..kbbbbbbbbbsk..
..kbbbbbbbbbsk..
..kbbbbbbbbbsk..
...kbbbbbbbsk...
..kkkkkkkkkkkk..
..kcllcccccllck.
..kkkkkkkkkkkkk.
..klckck.klckck.
...kkkk...kkkk..`,
    eyes: [
      [5, 6],
      [9, 6],
    ],
    mouth: [
      [6, 9],
      [7, 9],
      [8, 9],
    ],
  },
  robot: {
    rows: `
.......kk.......
.......nk.......
.......kk.......
..kkkkkkkkkkkk..
..khbbbbbbbbsk..
.kkbccccccccbkk.
.kbbccccccccbsk.
.kbbccccccccbsk.
.kkbccccccccbkk.
..kbbbbbbbbbsk..
..kkkkkkkkkkkk..
....kbbbbbsk....
...kkbllllskk...
...kkbllllskk...
....kbbbbbsk....
....kkk..kkk....`,
    eyes: [
      [5, 6],
      [10, 6],
    ],
    mouth: [],
  },
};

/** What an eye is made of, from its upper pixel. */
const EYES: Record<Mood, readonly Pixel[]> = {
  awake: [
    [0, 0],
    [0, 1],
  ],
  blink: [[0, 1]],
  think: [
    [1, 0],
    [1, 1],
  ],
  look: [
    [0, 1],
    [0, 2],
  ],
  happy: [
    [-1, 1],
    [0, 0],
    [1, 1],
  ],
  asleep: [
    [-1, 1],
    [0, 1],
    [1, 1],
  ],
};

/** Its eyes are close together, so that a smile needs a drawing of its own. */
const SMILE: readonly Pixel[] = [
  [4, 7],
  [5, 6],
  [6, 7],
  [8, 7],
  [9, 6],
  [10, 7],
  [6, 9],
  [7, 9],
  [8, 9],
];

export function faceOf(name: CharacterName, mood: Mood): Pixel[] {
  if (name === "peanut" && mood === "happy") return [...SMILE];
  const { eyes, mouth } = DRAWINGS[name];
  const isShut =
    mood === "asleep" ||
    (name === "peanut" && (mood === "look" || mood === "think"));
  return [
    ...eyes.flatMap(([x, y]) =>
      EYES[mood].map(([right, down]): Pixel => [x + right, y + down]),
    ),
    ...(isShut ? [] : mouth),
  ];
}

/** One rectangle for each run of pixels, so that no seam shows between two. */
export function pathOf(pixels: readonly Pixel[]): string {
  const all = [...pixels].sort(([ax, ay], [bx, by]) => ay - by || ax - bx);
  const runs: { x: number; y: number; long: number }[] = [];
  for (const [x, y] of all) {
    const last = runs.at(-1);
    if (last && last.y === y && last.x + last.long === x) last.long += 1;
    else runs.push({ x, y, long: 1 });
  }
  return runs
    .map(({ x, y, long }) => `M${x} ${y}h${long}v1h-${long}z`)
    .join("");
}

export const PARTS = {
  k: "line",
  b: "body",
  s: "shade",
  h: "shine",
  c: "cloth",
  l: "light",
  n: "nose",
} as const;
export type Part = (typeof PARTS)[keyof typeof PARTS];

/** Everything but the face, each part with the pixels that it is made of. */
function bodyOf(name: CharacterName): { part: Part; path: string }[] {
  const rows = DRAWINGS[name].rows.trim().split("\n");
  return Object.entries(PARTS).flatMap(([letter, part]) => {
    const pixels = rows.flatMap((row, y) =>
      [...row].flatMap((it, x): Pixel[] => (it === letter ? [[x, y]] : [])),
    );
    return pixels.length === 0 ? [] : [{ part, path: pathOf(pixels) }];
  });
}

/** Put together the first time that somebody looks at one. */
const bodies = new Map<CharacterName, ReturnType<typeof bodyOf>>();

export function drawingOf(name: CharacterName): ReturnType<typeof bodyOf> {
  const known = bodies.get(name) ?? bodyOf(name);
  bodies.set(name, known);
  return known;
}

/** For the test that every drawing has the size that it should have. */
export const rowsOf = (name: CharacterName): string[] =>
  DRAWINGS[name].rows.trim().split("\n");
