// Puts the app together. A part of the app adds its screens here, and the shell
// knows nothing about any of them.

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { projects } from "./nav/projects.tsx";
import { Sidebar } from "./nav/sidebar.tsx";
import { agents } from "./settings/agents.tsx";
import { Toasts } from "./settings/parts/toast.tsx";
import { settings } from "./settings/settings.tsx";
import { home } from "./shell/home.tsx";
import { Shell } from "./shell/shell.tsx";
import { charcoal } from "./shell/tokens/charcoal.ts";
import { applyPalette } from "./shell/tokens/palette.ts";
import { terminals } from "./terminal/screen.tsx";

applyPalette(charcoal);

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <Shell
      screens={[home, projects, terminals, agents, settings]}
      sidebar={<Sidebar />}
    />
    <Toasts />
  </StrictMode>,
);
