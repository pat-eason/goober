// Only the look of the plain page that is shown when the app keeps crashing. It
// has none of the app's own code in it, and its link works without this.

import "./layout/shell.css";
import { charcoal } from "./tokens/charcoal.ts";
import "./tokens/fonts.css";
import { applyPalette } from "./tokens/palette.ts";
import "./tokens/tokens.css";

applyPalette(charcoal);
