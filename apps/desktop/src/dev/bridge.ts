// Stands in for the app's channel to the node when there is no app
// around the page: in tests and in a plain browser. Commands and events
// go to a `supersonic-desktop-bridge` over HTTP instead, so the page runs
// the same bindings against the same mock node as the app does.
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";

export interface Bridge {
  /** Fetches what has happened and hands it to the listeners. */
  pull(): Promise<void>;
  /** Lets time pass, for a bridge started with a manual clock. */
  advance(ms: number): Promise<void>;
  stop(): void;
}

async function post(url: string, body: unknown): Promise<{ ok?: unknown; error?: unknown }> {
  const answer = await fetch(url, { method: "POST", body: JSON.stringify(body) });
  return (await answer.json()) as { ok?: unknown; error?: unknown };
}

/** Routes the page's commands and events to the bridge at `url`. With
 * `pollMs`, events are fetched that often; without, only on `pull`. */
export function installBridge(url: string, pollMs?: number): Bridge {
  mockIPC(
    async (command, args) => {
      const answer = await post(`${url}/invoke`, { cmd: command, args: args ?? {} });
      if ("error" in answer) throw answer.error;
      return answer.ok;
    },
    { shouldMockEvents: true },
  );
  let after = 0;
  let pulling: Promise<void> = Promise.resolve();
  const pullNow = async () => {
    const answer = await fetch(`${url}/events?after=${after}`);
    const { next, events } = (await answer.json()) as { next: number; events: unknown[] };
    after = next;
    for (const event of events) await emit("emitted", event);
  };
  // One at a time, so that events arrive in order.
  const pull = () => (pulling = pulling.then(pullNow, pullNow));
  const timer = pollMs ? setInterval(() => void pull().catch(() => {}), pollMs) : undefined;
  return {
    pull,
    advance: async (ms) => {
      await post(`${url}/advance`, { ms });
      await pull();
    },
    stop: () => {
      if (timer) clearInterval(timer);
      clearMocks();
    },
  };
}
