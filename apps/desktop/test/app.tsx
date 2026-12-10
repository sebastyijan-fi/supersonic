// Runs the whole app against a mock node of its own: a
// `supersonic-desktop-bridge` process with a clock that only the test
// moves.
import { act, render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { spawn, type ChildProcess } from "node:child_process";
import { createInterface } from "node:readline";

import { App } from "../src/App";
import { installBridge, type Bridge } from "../src/dev/bridge";
import type { Files } from "../src/platform";
import { href, type Route } from "../src/router";
import { tauriClient } from "../src/tauriClient";

// The query cache tells its screens on the next turn of the event loop.
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

const running: { child: ChildProcess; bridge: Bridge }[] = [];

export function stopApps() {
  opened.length = 0;
  for (const { child, bridge } of running.splice(0)) {
    bridge.stop();
    child.kill();
  }
}

/** Web addresses the app asked to open, in order. */
export const opened: string[] = [];

export const testFiles: Files = {
  chooseAudio: async () => ["/music/harbour/01 Harbour.wav", "/music/harbour/02 Breakwater.flac"],
  chooseImage: async () => "/music/harbour/cover.png",
  chooseFolder: async () => "/music/Night Ferry",
  onDrop: () => () => {},
  openExternal: (url) => void opened.push(url),
};

export async function startApp(options: { start?: "artist" | "listener"; route?: Route } = {}) {
  const bin = process.env.SUPERSONIC_BRIDGE_BIN;
  if (!bin) throw new Error("the bridge was not built");
  const args = ["--manual-clock", ...(options.start === "listener" ? ["--listener"] : [])];
  const child = spawn(bin, args, { stdio: ["ignore", "pipe", "inherit"] });
  // "listening on http://127.0.0.1:PORT token TOKEN"
  const [url, token] = await new Promise<[string, string]>((resolve, reject) => {
    createInterface(child.stdout!).once("line", (line) => {
      const words = line.split(" ");
      resolve([words[2]!, words[4]!]);
    });
    child.once("error", reject);
  });
  const bridge = installBridge(url, token);
  running.push({ child, bridge });

  window.location.hash = href(options.route ?? { name: "library" });
  const view = render(<App client={tauriClient} files={testFiles} />);
  return {
    ...view,
    user: userEvent.setup(),
    /** Lets time pass in the node, and delivers what happened. */
    advance: (ms: number) => act(() => bridge.advance(ms).then(settle)),
    /** Calls the node directly, as another window would. */
    node: tauriClient,
    pull: () => act(() => bridge.pull().then(settle)),
  };
}
