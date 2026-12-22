// The way into the search for the mouse, and where one learns the keys for it.

import { Button } from "../settings/parts/parts.tsx";
import { SearchIcon } from "./icons.tsx";
import { toggleSearch } from "./open.ts";
import "./search.css";

const KEYS = "Meta+K";

/** At the top of the list of sessions. */
export const SearchButton = () => (
  <button
    type="button"
    className="search-button"
    aria-keyshortcuts={KEYS}
    data-tour-part="search-button"
    onClick={toggleSearch}
  >
    <SearchIcon />
    <span>Search</span>
    <span className="search-shortcut" aria-hidden="true">
      ⌘K
    </span>
  </button>
);

/** In the top bar, where the window has no room for that list. */
export const SmallSearchButton = () => (
  <span className="search-button-small">
    <Button
      weight="quiet"
      aria-label="Search"
      aria-keyshortcuts={KEYS}
      title="Search, Command and K"
      onClick={toggleSearch}
    >
      <SearchIcon />
    </Button>
  </span>
);
