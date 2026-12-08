import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { sampleFiles, tauriFiles } from "./platform";
import { tauriClient } from "./tauriClient";
import "./styles.css";

async function start() {
  // In the app, the node is behind Tauri. In a plain browser (`npm run
  // dev` next to `npm run bridge`, which prints the address to open) it
  // is behind the bridge. A production build has no bridge code at all.
  const inApp = "__TAURI_INTERNALS__" in window;
  if (!inApp && import.meta.env.DEV) {
    const asked = new URLSearchParams(window.location.search);
    const [bridge, token] = [asked.get("bridge"), asked.get("token")];
    if (!bridge || !token) {
      document.body.textContent =
        "No node. Run `npm run bridge` in apps/desktop and open the address it prints.";
      return;
    }
    const { installBridge } = await import("./dev/bridge");
    installBridge(bridge, token, 250);
  }
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App client={tauriClient} files={inApp ? tauriFiles : sampleFiles} />
    </StrictMode>,
  );
}

void start();
