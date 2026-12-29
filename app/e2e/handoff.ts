// The way from a conversation to a coding tool, for tests: a conversation that
// somebody can hand off, the page in between, and what the tool was given.

import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { CodingRun } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import type { Runnable } from "../src/renderer/tools/names.ts";
import { Installed } from "./stand-ins.ts";
import { Run } from "./tools.ts";
import { checkout, expect, type Workspace } from "./workspace.ts";

export const ANSWER = `Here is what I would build.

- A button on the order page, below the total.
- Refunds go through \`src/payments/client.ts\`.

Two clicks must not refund twice.`;

/** So long that no window shows all of it at once. */
export const LONG = Array.from(
  { length: 60 },
  (_, at) => `Paragraph ${at + 1} says what is to be done, and why.`,
).join("\n\n");

export class Handoff {
  readonly ws: Workspace;
  readonly project: string;
  readonly session: string;
  readonly margo: string;
  /** Of the project. It is a checkout, on the branch main. */
  readonly folder: string;
  readonly installed: Installed;

  constructor(
    ws: Workspace,
    ids: { project: string; session: string; margo: string },
    folder: string,
    installed: Installed,
  ) {
    this.ws = ws;
    this.project = ids.project;
    this.session = ids.session;
    this.margo = ids.margo;
    this.folder = folder;
    this.installed = installed;
  }

  /** An agent has answered, and the conversation is in front of the user. */
  static async open(
    ws: Workspace,
    {
      tools = ["claude"],
      answer = ANSWER,
      title = "Refunds",
    }: { tools?: Runnable[]; answer?: string; title?: string } = {},
  ): Promise<Handoff> {
    const installed = new Installed(ws);
    await installed.shell("");
    // Nothing that is really on this Mac can be found, looked for as the engine
    // does.
    const found = execFileSync(
      "/bin/zsh",
      ["-lc", "command -v claude codex gh || true"],
      {
        env: { HOME: installed.home, PATH: "/usr/bin:/bin" },
        encoding: "utf8",
      },
    );
    expect(found.trim()).toBe("");
    for (const tool of tools) await installed.install(tool);
    const { margo } = await ws.onboard();
    await ws.call("secrets.set", { provider: "anthropic", key: "x" });
    const folder = await checkout(ws, "shop");
    const { project } = await ws.project([margo]);
    const { id: session } = await ws.call("session.create", {
      project_id: project,
      title,
    });
    const made = new Handoff(
      ws,
      { project, session, margo },
      folder,
      installed,
    );
    await made.says(answer);
    await made.show();
    return made;
  }

  /** Another session of the project, in which an agent has said this. */
  async another(title: string, answer: string): Promise<Handoff> {
    const { id: session } = await this.ws.call("session.create", {
      project_id: this.project,
      title,
    });
    const { ws, project, margo, folder, installed } = this;
    const made = new Handoff(
      ws,
      { project, session, margo },
      folder,
      installed,
    );
    await made.says(answer);
    return made;
  }

  /** The user asks, and the agent answers with this. */
  async says(answer: string, asked = "What would you build?"): Promise<void> {
    const { session: session_id } = this;
    await this.ws.script([{ text: [answer] }]);
    await this.ws.call("session.send_message", { session_id, text: asked });
    await this.ws.quiet(session_id);
  }

  get page(): Page {
    return this.ws.page;
  }

  // The ways there -----------------------------------------------------------------

  /** The conversation, or the plan. */
  async show(where: "main" | "plan" = "main"): Promise<void> {
    await this.page.evaluate((hash) => {
      location.hash = hash;
    }, `#/projects/session/${this.session}/${where}`);
    await expect(
      where === "main" ? this.fromTop : this.page.locator(".plan"),
    ).toBeVisible();
  }
  /** Above the conversation. */
  get fromTop(): Locator {
    return this.page.getByRole("link", { name: /^Hand off to / });
  }
  /** At the plan. It has another name while a tool is at work on it. */
  get fromPlan(): Locator {
    return this.page
      .locator(".plan")
      .getByRole("button", { name: /^Hand off (to |again$)/ });
  }
  /** At a document of the plan, for exactly that one. */
  get fromDocument(): Locator {
    return this.page
      .locator(".plan")
      .getByRole("button", { name: /^Hand off this plan to / });
  }
  /** At the top of the plan: what is at work on it. */
  get atWork(): Locator {
    return this.page.locator(".plan-header .handoff-at-work > li");
  }
  message(text: string): Locator {
    return this.page.locator("[data-message]").filter({ hasText: text });
  }

  // The page ---------------------------------------------------------------------------

  get at(): Locator {
    return this.page.locator(".handoff");
  }
  get heading(): Locator {
    return this.at.getByRole("heading", { level: 2 });
  }
  get bar(): Locator {
    return this.at.getByRole("region", { name: "Next step" });
  }
  get news(): Locator {
    return this.bar.locator(".handoff-says");
  }
  get field(): Locator {
    return this.at.getByRole("textbox", { name: "What should be done" });
  }
  get start(): Locator {
    return this.bar.getByRole("button", { name: /^Start / });
  }
  /** To one that is open: now, when it's done, or now after all. */
  get send(): Locator {
    return this.bar.getByRole("button", { name: /^Send / });
  }
  get readOn(): Locator {
    return this.bar.getByRole("button", { name: "Read on" });
  }
  /** Where another one is chosen, when there are several. */
  get tools(): Locator {
    return this.at.getByRole("group", { name: "Coding tool" });
  }
  button(name: string | RegExp): Locator {
    return this.at.getByRole("button", {
      name,
      exact: typeof name === "string",
    });
  }
  /** A line of the facts beside the text. */
  fact(name: string): Locator {
    return this.at.locator(`.handoff-facts dt:text-is("${name}") + dd`);
  }
  /** All that the tool gets, as it is on the page. */
  async text(): Promise<string> {
    return (await this.at.locator(".handoff-text").textContent()) ?? "";
  }

  async is(stage: string): Promise<void> {
    await expect(this.at).toHaveAttribute("data-stage", stage);
  }
  /** The engine has answered, and Start counts if there is one, and Send. */
  async isReady(): Promise<void> {
    await this.is("ready");
    await expect(this.bar.locator("[data-ready]")).not.toHaveCount(0);
  }
  /** To the end of what is there. How often it took a click. */
  async readAll(): Promise<number> {
    await this.is("ready");
    const clicks = await this.toEnd();
    await this.isReady();
    return clicks;
  }
  /** The same with the open tasks. After that they can be confirmed. */
  async readTasks(): Promise<number> {
    await this.is("open_tasks");
    await expect(this.at.locator(".handoff-task")).not.toHaveCount(0);
    return this.toEnd();
  }
  /** So often somebody has to go on who looks at the page each time. */
  async toEnd(goOn = () => this.readOn.click()): Promise<number> {
    let times = 0;
    while (await this.#goesOn()) {
      await goOn();
      times += 1;
    }
    return times;
  }
  /** The button for so many of them. */
  confirm(tasks: number): Locator {
    const name = tasks === 1 ? "Confirm 1 task" : `Confirm ${tasks} tasks`;
    return this.bar.getByRole("button", { name, exact: true });
  }
  /** From the open tasks to the text. */
  async confirms(tasks: number): Promise<void> {
    await this.readTasks();
    await expect(this.confirm(tasks)).toHaveAttribute("data-ready");
    await this.confirm(tasks).click();
    await this.is("ready");
  }
  /** The same, and to the tool at work. */
  async confirmAndStart(tasks: number): Promise<CodingRun> {
    await this.confirms(tasks);
    await this.readAll();
    await this.start.click();
    await this.hasStarted();
    return this.run();
  }
  /** The tool has the text, and the user is at the plan again. */
  async hasStarted(): Promise<void> {
    await expect(this.at).toHaveCount(0);
    await expect(this.page.locator(".plan-header h2")).toHaveText("Plan");
  }
  /** Whether there is more, once the page has noticed what is in view now. */
  async #goesOn(): Promise<boolean> {
    await this.page.evaluate(async () => {
      for (let frames = 0; frames < 5; frames++)
        await new Promise(requestAnimationFrame);
    });
    return this.readOn.isVisible();
  }

  /** Write this in the place of what is there. */
  async write(text: string): Promise<void> {
    await this.button("Edit").click();
    await this.field.fill(text);
    await this.button("Done writing").click();
  }

  // What came of it -----------------------------------------------------------------------

  async runs(): Promise<CodingRun[]> {
    const { items } = await this.ws.call("coding_run.list", {
      project_id: this.project,
    });
    return items;
  }
  /** The only build there is, once it has its terminal. The engine lists it before. */
  async run(): Promise<CodingRun> {
    let runs: CodingRun[] = [];
    await expect
      .poll(async () => {
        runs = await this.runs();
        return runs.map(({ terminal_id }) => typeof terminal_id);
      })
      .toEqual(["string"]);
    return runs[0] as CodingRun;
  }
  /** What the program of a build was started with. */
  async given(run: CodingRun): Promise<{ text: string; folder: string }> {
    const path = join(
      this.installed.home,
      "tools",
      run.terminal_id ?? "",
      "call",
    );
    let told: { argv: string[]; cwd: string } | undefined;
    await expect(async () => {
      told = JSON.parse(await readFile(path, "utf8"));
    }).toPass({ timeout: 60_000 });
    return { text: told?.argv.at(-1) ?? "", folder: told?.cwd ?? "" };
  }
  /** Its program ends by itself. */
  async ends(run: CodingRun): Promise<void> {
    await (await new Run(this.ws, run).ready()).ends();
  }
}
