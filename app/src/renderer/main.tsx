// Puts the app together. A part of the app adds its screens here, and the shell
// knows nothing about any of them.

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { listenForStandard } from "./appearance/change.ts";
import { Appearance, applyFirstLook } from "./appearance/look.tsx";
import { SidebarEdge } from "./appearance/sidebar-edge.tsx";
import { EditorQuestion } from "./editors/question.tsx";
import { FindKeys } from "./find/keys.tsx";
import { guide, listenForGuide } from "./guide/guide.tsx";
import { home } from "./home/home.tsx";
import { listenForNext, listenForNotified } from "./inbox/next.ts";
import { beginAtLastPlace } from "./nav/last-place.ts";
import { projects } from "./nav/projects.tsx";
import { Sidebar } from "./nav/sidebar.tsx";
import { SendDialog } from "./review/send/dialog.tsx";
import { listenForSearch } from "./search/open.ts";
import { Search } from "./search/search.tsx";
import { agents } from "./settings/agents.tsx";
import { Toasts } from "./settings/parts/toast.tsx";
import { listenForSettings, settings } from "./settings/settings.tsx";
import { Shell } from "./shell/shell.tsx";
import { addFonts } from "./shell/tokens/fonts.ts";
import { terminals } from "./terminal/screen.tsx";

addFonts();
applyFirstLook();
listenForStandard();
listenForSettings();
listenForGuide();
listenForSearch();
listenForNext();
await beginAtLastPlace();
listenForNotified();

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <Appearance />
    <Shell
      screens={[home, projects, terminals, agents, guide, settings]}
      sidebar={<Sidebar />}
      sidebarEdge={<SidebarEdge />}
    />
    <Search />
    <FindKeys />
    <Toasts />
    <EditorQuestion />
    <SendDialog />
  </StrictMode>,
);
