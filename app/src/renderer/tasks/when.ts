// When something was done to a task, as the end of a sentence: "today at 2:58 PM".

import { onDay } from "../home/when.ts";

const time = new Intl.DateTimeFormat("en", { timeStyle: "short" });

export const momentOf = (then: number, now: number): string =>
  `${onDay(then, now)} at ${time.format(then)}`;
