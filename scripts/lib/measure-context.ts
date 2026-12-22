// The part of scripts/measure-context.sh that talks to the engine.
// Usage: measure-context.ts DATA_DIR FOLDER [messages ...]

import { EngineClient } from "./engine-client.ts";

const TIMES = 40;
/** 800 and 200 bytes: 5,000 messages are half of what a large model can read. */
const REPLY = "It is one more join and it saves a second migration later. "
  .repeat(14)
  .slice(0, 800);
const QUESTION = "Where should the card live, and what breaks if we move it? "
  .repeat(4)
  .slice(0, 200);

const [dataDir = "", folder = "", ...counts] = process.argv.slice(2);
const steps = counts.length > 0 ? counts.map(Number) : [10, 1_000, 5_000];
const engine = await EngineClient.connect(dataDir);

type Made = { value: { id: string; agent: { id: string } } };
const make = async (method: string, params: Record<string, unknown>) =>
  ((await engine.call(method, params)) as Made).value;

await engine.call("limits.set", { burst_ask: "off", daily_stop: "off" });
const agents: string[] = [];
for (const [handle, provider, model] of [
  ["margo", "anthropic", "claude-opus-5-5"],
  ["ivy", "openai", "gpt-6.1-sol"],
  ["finch", "fireworks", "accounts/fireworks/models/any"],
]) {
  await engine.call("secrets.set", { provider, key: "x" });
  const made = { handle, name: handle, provider, model };
  agents.push((await make("agent.create", made)).agent.id);
}
const channel = await make("channel.create", { name: "Garden", agents });
const project = await make("project.create", {
  channel_id: channel.id,
  name: "Pond",
  workspace: { kind: "folder", path: folder },
});
const { id: session_id } = await make("session.create", {
  project_id: project.id,
});

/** Half of all calls take less than the first number, and all but 5% the second. */
async function measure(method: string): Promise<string> {
  const took: number[] = [];
  for (let time = 0; time < TIMES; time++) {
    const from = performance.now();
    await engine.call(method, { session_id });
    took.push(performance.now() - from);
  }
  took.sort((a, b) => a - b);
  const at = (share: number) =>
    (took[Math.floor(share * (TIMES - 1))] ?? 0).toFixed(1);
  return `${at(0.5)} ms (${at(0.95)} ms)`;
}

console.log("messages | context.meter, 3 agents | message.list, newest part");
await engine.call("events.subscribe", { since_seq: 0 });
let there = 0;
for (const messages of steps) {
  for (; there < messages; there += 2) {
    await engine.call("fake.script", {
      provider: "anthropic",
      replies: [{ text: [REPLY] }],
    });
    await engine.call("session.send_message", { session_id, text: QUESTION });
    await engine.until("message.completed");
  }
  const meter = await measure("context.meter");
  console.log(`${there} | ${meter} | ${await measure("message.list")}`);
}
engine.close();
