// Puts the app together. A part of the app adds its screens here, and the shell
// knows nothing about any of them.

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { home } from "./shell/home.tsx";
import { Shell } from "./shell/shell.tsx";
import { charcoal } from "./shell/tokens/charcoal.ts";
import { applyPalette } from "./shell/tokens/palette.ts";

applyPalette(charcoal);

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <Shell
      screens={[home]}
      sidebar={<p className="empty">Channels and projects are listed here.</p>}
    />
  </StrictMode>,
);
