import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { sampleFiles, tauriFiles } from "./platform";
import { tauriClient } from "./tauriClient";
import "./styles.css";

async function start() {
  // In the app, the node is behind Tauri. In a plain browser (`npm run
  // dev` next to `npm run bridge`) it is behind the bridge.
  const inApp = "__TAURI_INTERNALS__" in window;
  if (!inApp) {
    const { installBridge } = await import("./dev/bridge");
    // `?bridge=http://127.0.0.1:1431` picks another bridge, for looking
    // at two mock nodes side by side.
    const asked = new URLSearchParams(window.location.search).get("bridge");
    installBridge(asked ?? "http://127.0.0.1:1421", 250);
  }
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App client={tauriClient} files={inApp ? tauriFiles : sampleFiles} />
    </StrictMode>,
  );
}

void start();
