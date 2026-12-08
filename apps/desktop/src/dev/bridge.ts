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

type Answer = { ok?: unknown; error?: unknown };

async function ask(url: string, token: string, body?: unknown): Promise<Response> {
  const answer = await fetch(url, {
    method: body === undefined ? "GET" : "POST",
    headers: { "X-Bridge-Token": token },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (answer.status === 403) throw new Error("the bridge refused the token");
  return answer;
}

/** Routes the page's commands and events to the bridge at `url`, which
 * lets in only who knows the `token` it printed when it started. With
 * `pollMs`, events are fetched that often; without, only on `pull`. */
export function installBridge(url: string, token: string, pollMs?: number): Bridge {
  mockIPC(
    async (command, args) => {
      const sent = await ask(`${url}/invoke`, token, { cmd: command, args: args ?? {} });
      const answer = (await sent.json()) as Answer;
      if ("error" in answer) throw answer.error;
      return answer.ok;
    },
    { shouldMockEvents: true },
  );
  let after = 0;
  let pulling: Promise<void> = Promise.resolve();
  const pullNow = async () => {
    const answer = await ask(`${url}/events?after=${after}`, token);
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
      await ask(`${url}/advance`, token, { ms });
      await pull();
    },
    stop: () => {
      if (timer) clearInterval(timer);
      clearMocks();
    },
  };
}
