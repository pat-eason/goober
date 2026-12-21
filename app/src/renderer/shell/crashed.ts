// Only the look of the plain page that is shown when the app keeps crashing. It
// has none of the app's own code in it, and its link works without this. It is
// always the standard look, which everybody can read.

import "./layout/shell.css";
import { charcoal } from "./tokens/charcoal.ts";
import { addFonts } from "./tokens/fonts.ts";
import { applyPalette } from "./tokens/palette.ts";
import "./tokens/tokens.css";

addFonts();
applyPalette(charcoal);
