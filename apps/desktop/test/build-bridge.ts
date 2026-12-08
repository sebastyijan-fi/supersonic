// Builds the mock node's bridge once, before any test runs, and tells
// the tests where it is.
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

export default function setup() {
  const root = fileURLToPath(new URL("../../..", import.meta.url));
  const out = execFileSync(
    "cargo",
    [
      "build",
      "--locked",
      "-q",
      "-p",
      "supersonic-desktop-backend",
      "--features",
      "test-bridge",
      "--message-format=json",
    ],
    { cwd: root, encoding: "utf8", maxBuffer: 64 << 20, stdio: ["ignore", "pipe", "inherit"] },
  );
  for (const line of out.split("\n")) {
    if (!line.includes('"supersonic-desktop-bridge"')) continue;
    const message = JSON.parse(line) as { executable?: string | null };
    if (message.executable) {
      process.env.SUPERSONIC_BRIDGE_BIN = message.executable;
      return;
    }
  }
  throw new Error("cargo did not build supersonic-desktop-bridge");
}
