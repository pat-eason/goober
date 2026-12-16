// The two halves of scripts/test-crash-midstream.sh that talk to the engine.
// Usage: crash-midstream.ts before|after DATA_DIR FOLDER

import { EngineClient } from "./engine-client.ts";

const [half, dataDir = "", folder = ""] = process.argv.slice(2);

type Made = { value: { id: string; agent: { id: string } } };

/** Start a reply, and return while it is still being written. */
async function before(engine: EngineClient): Promise<void> {
  const provider = "anthropic";
  await engine.call("secrets.set", { provider, key: "fake-key" });
  await engine.call("limits.set", { burst_ask: "off", daily_stop: "off" });
  const make = async (method: string, params: Record<string, unknown>) =>
    (await engine.call(method, params)) as Made;
  const { agent } = (
    await make("agent.create", {
      handle: "ana",
      name: "Ana",
      provider,
      model: "claude-opus-5",
    })
  ).value;
  const channel = await make("channel.create", {
    name: "Garden",
    agents: [agent.id],
  });
  const project = await make("project.create", {
    channel_id: channel.value.id,
    name: "Pond",
    workspace: { kind: "folder", path: folder },
  });
  const session = await make("session.create", {
    project_id: project.value.id,
  });
  await engine.call("events.subscribe", { since_seq: 0 });
  await engine.call("fake.script", {
    provider,
    replies: [{ text: ["Half a reply"], open: true }],
  });
  await engine.call("session.send_message", {
    session_id: session.value.id,
    text: "Hello",
  });
  await engine.until("message.part_saved");
}

/** The engine that finds it is there. It has nothing to say about it. */
async function after(engine: EngineClient): Promise<void> {
  const usage = await engine.call("usage.today");
  if (!(Number(usage.spent_micro_usd) > 0)) throw new Error("the cost is lost");
}

const engine = await EngineClient.connect(dataDir);
await (half === "before" ? before(engine) : after(engine));
engine.close();
