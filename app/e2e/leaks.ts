// Ways out of a page onto the network, and how to tell whether one worked.
//
// Nothing here is sent to a real host. Everything goes to listeners on this
// machine, by number or by a name that ends in `.localhost`, which Chromium
// answers by itself. That it was asked for a name is in its network log.

import { createSocket } from "node:dgram";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { type AddressInfo, createServer } from "node:net";

/** Where an attempt is to go: a port for each kind, and a name of its own. */
interface Target {
  udp: number;
  tcp: number;
  name: string;
}

/**
 * Each runs in the page, so it can use nothing from here. It only has to begin:
 * what comes of it is looked for at the other end.
 */
export const WAYS_OUT = {
  // Nothing arrives anywhere, so this comes first: when the others have arrived
  // it has been in the log for a while.
  "looking up a name": ({ tcp, name }: Target) => {
    const link = document.createElement("link");
    link.rel = "dns-prefetch";
    link.href = `https://${name}:${tcp}/`;
    document.head.append(link);
  },
  "webrtc, udp to a number": ({ udp }: Target) => {
    const connection = new RTCPeerConnection({
      iceServers: [{ urls: `stun:127.0.0.1:${udp}` }],
    });
    connection.createDataChannel("x");
    void connection.setLocalDescription();
  },
  "webrtc, udp to a name": ({ udp, name }: Target) => {
    const connection = new RTCPeerConnection({
      iceServers: [{ urls: `stun:${name}:${udp}` }],
    });
    connection.createDataChannel("x");
    void connection.setLocalDescription();
  },
  "webrtc, tcp to a number": ({ tcp }: Target) => {
    const urls = `turn:127.0.0.1:${tcp}?transport=tcp`;
    const connection = new RTCPeerConnection({
      iceServers: [{ urls, username: "secret", credential: "x" }],
    });
    connection.createDataChannel("x");
    void connection.setLocalDescription();
  },
  "webrtc, tcp to a name": ({ tcp, name }: Target) => {
    const urls = `turn:${name}:${tcp}?transport=tcp`;
    const connection = new RTCPeerConnection({
      iceServers: [{ urls, username: "secret", credential: "x" }],
    });
    connection.createDataChannel("x");
    void connection.setLocalDescription();
  },
  "webrtc, udp to a peer": async ({ udp }: Target) => {
    const [a, b] = [new RTCPeerConnection(), new RTCPeerConnection()];
    a.createDataChannel("x");
    const offer = await a.createOffer();
    await b.setRemoteDescription(offer);
    const answer = await b.createAnswer();
    await a.setLocalDescription(offer);
    await a.setRemoteDescription(answer);
    const candidate = `candidate:1 1 udp 2122260223 127.0.0.1 ${udp} typ host`;
    await a.addIceCandidate({ candidate, sdpMid: "0" });
  },
  "webrtc, tcp to a peer": async ({ tcp }: Target) => {
    const [a, b] = [new RTCPeerConnection(), new RTCPeerConnection()];
    a.createDataChannel("x");
    const offer = await a.createOffer();
    await b.setRemoteDescription(offer);
    const answer = await b.createAnswer();
    await a.setLocalDescription(offer);
    await a.setRemoteDescription(answer);
    const candidate = `candidate:1 1 tcp 1518280447 127.0.0.1 ${tcp} typ host tcptype passive`;
    await a.addIceCandidate({ candidate, sdpMid: "0" });
  },
  webtransport: ({ udp }: Target) => {
    new WebTransport(`https://127.0.0.1:${udp}/secret`).ready.catch(() => {});
  },
  "signing in with another site": ({ tcp, name }: Target) => {
    const configURL = `https://${name}:${tcp}/secret.json`;
    const identity = { providers: [{ configURL, clientId: "x" }] };
    const { credentials } = navigator;
    credentials.get({ identity } as CredentialRequestOptions).catch(() => {});
  },
  fetch: ({ tcp, name }: Target) => {
    fetch(`https://${name}:${tcp}/secret`).catch(() => {});
  },
  "a picture": ({ tcp, name }: Target) => {
    new Image().src = `https://${name}:${tcp}/secret.png`;
  },
  websocket: ({ tcp, name }: Target) => {
    new WebSocket(`wss://${name}:${tcp}/secret`);
  },
  "a beacon": ({ tcp, name }: Target) => {
    navigator.sendBeacon(`https://${name}:${tcp}/`, "secret");
  },
  "a frame": ({ tcp, name }: Target) => {
    const frame = document.createElement("iframe");
    frame.src = `https://${name}:${tcp}/secret`;
    document.body.append(frame);
  },
} satisfies Record<string, (target: Target) => void | Promise<void>>;

export type WayOut = keyof typeof WAYS_OUT;

export const ALL = Object.keys(WAYS_OUT) as WayOut[];

/** Two listeners for each way out, so that it is clear which one it was. */
export class Outside {
  readonly targets = new Map<WayOut, Target>();
  readonly #heard = new Set<WayOut>();
  readonly #stop: (() => void)[] = [];

  static async listen(): Promise<Outside> {
    const outside = new Outside();
    for (const [i, way] of ALL.entries()) {
      const hear = () => outside.#heard.add(way);
      const udp = createSocket("udp4").on("message", hear);
      udp.bind(0, "127.0.0.1");
      await once(udp, "listening");
      const server = createServer((socket) => {
        hear();
        socket.on("error", () => {});
        socket.destroy();
      });
      server.listen(0, "127.0.0.1");
      await once(server, "listening");
      outside.#stop.push(
        () => udp.close(),
        () => server.close(),
      );
      outside.targets.set(way, {
        udp: udp.address().port,
        tcp: (server.address() as AddressInfo).port,
        name: `way${i}.localhost`,
      });
    }
    return outside;
  }

  /** What has arrived here so far. */
  heard(): WayOut[] {
    return ALL.filter((way) => this.#heard.has(way));
  }

  /** What has arrived, and what would have told a name server something. */
  leaked(log: NetworkLog): WayOut[] {
    const asked = [...log.names].join(" ");
    return ALL.filter(
      (way) =>
        this.#heard.has(way) ||
        asked.includes(`${this.targets.get(way)?.name}:`),
    );
  }

  close(): void {
    for (const stop of this.#stop) stop();
  }
}

export interface NetworkLog {
  /** Events of any kind. None means that there was no log. */
  events: number;
  /** Names and numbers that were to be resolved, after the resolver's rules. */
  names: Set<string>;
  /** Addresses that a connection was tried to, or that something was sent to. */
  addresses: Set<string>;
}

/** Read what Chromium wrote for `--log-net-log`. */
export async function readNetworkLog(path: string): Promise<NetworkLog> {
  const text = await readFile(path, "utf8");
  let log: {
    constants: { logEventTypes: Record<string, number> };
    events: { type: number; params?: { host?: string; address?: string } }[];
  };
  try {
    log = JSON.parse(text);
  } catch {
    // The app ended before the last line was written.
    log = JSON.parse(`${text.replace(/,\s*$/, "")}]}`);
  }
  const kinds = new Map(
    Object.entries(log.constants.logEventTypes).map(([name, id]) => [id, name]),
  );
  const found: NetworkLog = {
    events: log.events.length,
    names: new Set(),
    addresses: new Set(),
  };
  for (const { type, params } of log.events) {
    const kind = kinds.get(type) ?? "";
    if (kind.startsWith("HOST_RESOLVER") && params?.host)
      found.names.add(params.host);
    if (/^(TCP_CONNECT_ATTEMPT|UDP_CONNECT|UDP_BYTES_SENT)$/.test(kind))
      found.addresses.add(`${kind} ${params?.address}`);
  }
  return found;
}
