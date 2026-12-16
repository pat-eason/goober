// The icons a channel or project can have, each one line on a grid of 16 by 16,
// by the names that the engine stores.

import type { Color, Icon } from "@goober/protocol";

export const GLYPHS: Readonly<Record<Icon, string>> = {
  cart: "M2 3h1.8l1.6 7h6.8l1.5-5H4.6M6.3 13h.01M11.3 13h.01",
  tag: "M2.5 7.5v-5h5l6 6-5 5zM5.3 5.3h.01",
  card: "M2 4h12v8.5H2zM2 7h12M4.5 10H7",
  leaf: "M3 13.5c0-6.5 3-10.5 10.5-11 0 7.5-4 10.5-9 9M3 13.5c1.5-3.5 3.5-5.5 6.5-7",
  rocket:
    "M6 10 4 8c1-3.500 3.500-5.500 9-6-.5 5.500-2.500 8-6 9zM4 8H2.200L4 5.700M8 12v1.800l2.300-1.800M9.800 6.200h.01",
  bolt: "M9 1.800 3.500 9h4L7 14.200 12.500 7h-4z",
  book: "M3 3.500c2-.8 3.600-.5 5 .6 1.400-1.100 3-1.400 5-.6v9c-2-.8-3.600-.5-5 .6-1.400-1.100-3-1.400-5-.6zM8 4.100v9",
  layers: "M8 2.500l6 3-6 3-6-3zM2 8.200l6 3 6-3M2 10.900l6 3 6-3",
  box: "M2.500 5 8 2l5.500 3v6L8 14l-5.500-3zM2.500 5 8 8l5.500-3M8 8v6",
  flask:
    "M6.300 2h3.400M7 2v4l-3.800 6.300c-.4.8.1 1.700 1 1.700h7.600c.9 0 1.400-.9 1-1.700L9 6V2M5 10h6",
  shield: "M8 2l5 2v4c0 3-2 5-5 6-3-1-5-3-5-6V4z",
  flag: "M4 14V2.500M4 3h8l-1.800 2.800L12 8.500H4",
  chart: "M2.500 13.500h11M4.500 11V8M8 11V3.500M11.500 11V6",
  globe:
    "M8 2.200a5.800 5.800 0 1 0 0 11.600A5.800 5.800 0 0 0 8 2.200zM2.200 8h11.600M8 2.200c3 3.300 3 8.300 0 11.600M8 2.200c-3 3.300-3 8.300 0 11.600",
  compass:
    "M8 2.200a5.800 5.800 0 1 0 0 11.600A5.800 5.800 0 0 0 8 2.200zM10.500 5.500 9 9l-3.500 1.500L7 7z",
  wrench:
    "M10.500 2.700a3.500 3.500 0 0 0-4 4.600L2.500 11.300l2.200 2.200 4-4a3.500 3.500 0 0 0 4.600-4L11 7.700 8.700 7.300 8.300 5z",
  bell: "M4 11V7a4 4 0 0 1 8 0v4l1.200 1.200H2.800zM6.800 14h2.400",
  camera:
    "M2 5h2.500L6 3h4l1.500 2H14v8H2zM8 6.800a2.200 2.200 0 1 0 0 4.400 2.200 2.200 0 0 0 0-4.400z",
};

/** The names people read. Nobody can tell eight soft colours apart for sure. */
export const COLOR_NAMES: Readonly<Record<Color, string>> = {
  rose: "Rose",
  lilac: "Lilac",
  periwinkle: "Periwinkle",
  sky: "Sky",
  mint: "Mint",
  sage: "Sage",
  sand: "Sand",
  grey: "Grey",
};

export const ICON_NAMES: Readonly<Record<Icon, string>> = {
  cart: "Cart",
  tag: "Tag",
  card: "Card",
  leaf: "Leaf",
  rocket: "Rocket",
  bolt: "Bolt",
  book: "Book",
  layers: "Layers",
  box: "Box",
  flask: "Flask",
  shield: "Shield",
  flag: "Flag",
  chart: "Chart",
  globe: "Globe",
  compass: "Compass",
  wrench: "Wrench",
  bell: "Bell",
  camera: "Camera",
};
