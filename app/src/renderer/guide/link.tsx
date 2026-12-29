// For a screen that is empty, or a word that somebody may not know yet: one quiet
// question that leads to its answer.

import "./guide.css";
import { GUIDE_NAME, guideAt, type IdeaId, ideaOf } from "./ideas.ts";

/** Without an idea it leads to all of them. */
export const WhatIs = ({ idea }: { idea?: IdeaId }) => (
  <a className="what-is" href={guideAt(idea)}>
    {idea ? ideaOf(idea).asks : GUIDE_NAME}
  </a>
);
