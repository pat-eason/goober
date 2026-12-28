import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
vi.mock("./data/talk.ts", () => ({}));
const { isForPlan, ReplyCost } = await import("./cost.tsx");

const said = (basis: string, micro_usd: number | null = null) =>
  renderToStaticMarkup(<ReplyCost cost={{ basis, micro_usd }} />);

test("a reply says who paid, as far as anybody told Goober", () => {
  expect(said("plan")).toBe(
    '<span title="Your plan pays for this reply">On your plan</span>',
  );
  // ChatGPT takes both, and says of no reply which of them it was.
  expect(said("plan_or_credits")).toBe(
    '<span title="OpenAI takes this from your ChatGPT plan or your credits and doesn&#x27;t say which">Plan or credits</span>',
  );
  expect(said("unknown")).toContain("Cost unknown");
  expect(said("measured", 12_000)).toContain("$0.012");
});

test("only what is for a plan has cost nothing when nothing came", () => {
  const is = (basis: string) => isForPlan({ basis, micro_usd: null });
  expect(["plan", "plan_or_credits"].map(is)).toEqual([true, true]);
  // A key may have paid for it, and that is worth knowing.
  expect(["unknown", "measured", "estimated"].some(is)).toBe(false);
});
