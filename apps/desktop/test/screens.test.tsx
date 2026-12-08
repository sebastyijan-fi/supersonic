import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { startApp } from "./app";

describe("each screen, against the mock node", () => {
  it("library: own releases, pinned artists and what is held", async () => {
    await startApp();
    expect(await screen.findByRole("heading", { name: "Your releases" })).toBeVisible();
    expect(screen.getByRole("link", { name: "Night Ferry" })).toBeVisible();
    expect(screen.getByText("Kivi Kollektiv", { selector: "strong" })).toBeVisible();
    const held = screen.getByRole("list", { name: "Music on this device" });
    expect(await within(held).findByRole("link", { name: "Tidelines" })).toBeVisible();
    // A pinned artist's release shows even before any of it is here.
    expect(within(held).getByRole("button", { name: "Play First Frost" })).toBeDisabled();
  });

  it("library: stop backing an artist up", async () => {
    const app = await startApp();
    await app.user.click(await screen.findByRole("button", { name: "Stop backing up Aava" }));
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Stop backing up Aava" })).toBeNull(),
    );
    expect(screen.getByRole("button", { name: "Stop backing up Kivi Kollektiv" })).toBeVisible();
  });

  it("release page and player: play, see the source, pin the artist", async () => {
    const app = await startApp({ route: { name: "release", id: "static-shortwave" } });
    expect(await screen.findByRole("heading", { name: "Shortwave" })).toBeVisible();
    expect(screen.getByRole("img", { name: "Cover of Shortwave" })).toBeVisible();
    expect(screen.getAllByRole("row")).toHaveLength(4);

    const pin = screen.getByRole("button", { name: "Back up this artist" });
    expect(pin).toHaveAttribute("aria-pressed", "false");
    await app.user.click(pin);
    expect(await screen.findByRole("button", { name: /Backing up this artist/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // A track that is not here comes from the artist's server.
    const player = screen.getByRole("contentinfo", { name: "Player" });
    expect(within(player).getByText("Nothing is playing")).toBeVisible();
    await app.user.click(screen.getByRole("button", { name: "Play Numbers Station" }));
    await app.advance(1000);
    expect(within(player).getByText("Numbers Station")).toBeVisible();
    const source = within(player).getByRole("status", { name: "Where the audio comes from" });
    expect(source).toHaveTextContent("From the artist's server");
    expect(source).toHaveTextContent(/of 4\.2 MB/);

    // Once it has all arrived it plays from this device.
    await app.advance(6000);
    expect(source).toHaveTextContent("On this device");
    expect(within(player).getByText("0:06")).toBeVisible();

    await app.user.click(within(player).getByRole("button", { name: "Pause" }));
    await app.pull();
    expect(within(player).getByRole("button", { name: "Play" })).toBeVisible();
    await app.user.click(within(player).getByRole("button", { name: "Next track" }));
    await app.pull();
    expect(within(player).getByText("Sign-off")).toBeVisible();
    expect(within(player).getByRole("button", { name: "Next track" })).toBeDisabled();
  });

  it("player: a held track plays from this device; one from peers says so", async () => {
    const app = await startApp({ route: { name: "release", id: "aava-first-frost" } });
    await app.user.click(await screen.findByRole("button", { name: "Play First Frost" }));
    await app.advance(500);
    expect(screen.getByRole("status", { name: "Where the audio comes from" })).toHaveTextContent(
      "From 3 listeners' devices",
    );
  });

  it("your server: status, going offline, unpairing and pairing again", async () => {
    const app = await startApp({ route: { name: "server" } });
    expect(await screen.findByText("origin.example.net is online.")).toBeVisible();
    expect(screen.getByText("Releases served").nextElementSibling).toHaveTextContent("2");
    expect(screen.getByText("Traffic this month").nextElementSibling).toHaveTextContent("1.4 GB");

    // The fake server is silent from 50 s to 60 s.
    await app.advance(51_000);
    expect(screen.getByText(/origin.example.net is not answering/)).toBeVisible();
    await app.advance(10_000);
    expect(screen.getByText("origin.example.net is online.")).toBeVisible();

    await app.user.click(screen.getByRole("button", { name: "Unpair this server" }));
    const dialog = await screen.findByRole("alertdialog");
    await app.user.click(within(dialog).getByRole("button", { name: "Unpair" }));
    const code = await screen.findByLabelText("Pairing code");

    await app.user.type(code, "nope");
    await app.user.click(screen.getByRole("button", { name: "Pair" }));
    expect(await screen.findByText("A pairing code looks like ABCD-1234.")).toBeVisible();
    await app.user.clear(code);
    await app.user.type(code, "0000-0000");
    await app.user.click(screen.getByRole("button", { name: "Pair" }));
    expect(await screen.findByText(/did not accept that code/)).toBeVisible();
    await app.user.clear(code);
    await app.user.type(code, "abcd 1234");
    await app.user.click(screen.getByRole("button", { name: "Pair" }));
    expect(await screen.findByText("origin.example.net is online.")).toBeVisible();
  });

  it("sharing: usage, and limits that are checked and saved", async () => {
    const app = await startApp({ route: { name: "sharing" } });
    expect(await screen.findByText(/Sharing with 4 devices/)).toBeVisible();
    expect(screen.getByText(/Uploaded this month: 3\.2 GB of 50\.0 GB/)).toBeVisible();
    expect(screen.getByRole("progressbar", { name: "Storage used" })).toBeVisible();

    const storage = screen.getByLabelText("Storage limit (GB)");
    await app.user.clear(storage);
    expect(screen.getByText("Allow at least 1 GB of storage.")).toBeVisible();
    expect(screen.getByRole("button", { name: "Save limits" })).toBeDisabled();
    await app.user.type(storage, "40");

    expect(screen.getByRole("switch", { name: /Share only on Wi-Fi/ })).toBeChecked();
    // Quiet hours around the mock's clock, which starts at noon.
    await app.user.click(screen.getByRole("switch", { name: /Quiet hours/ }));
    await app.user.clear(screen.getByLabelText("From"));
    await app.user.type(screen.getByLabelText("From"), "11:00");
    await app.user.clear(screen.getByLabelText("to"));
    await app.user.type(screen.getByLabelText("to"), "13:00");
    await app.user.click(screen.getByRole("button", { name: "Save limits" }));
    expect(await screen.findByText("Saved.")).toBeVisible();
    await app.pull();
    expect(screen.getByText("Paused: it is quiet hours.")).toBeVisible();
    expect(screen.getByText(/of 40\.0 GB/)).toBeVisible();
    expect(await app.node.getSharingLimits()).toEqual({
      storageCapBytes: 40e9,
      monthlyUploadCapBytes: 50e9,
      wifiOnly: true,
      quietHours: { startMinute: 660, endMinute: 780 },
    });
  });

  it("artist identity: an artist who has backed up sees no key", async () => {
    await startApp({ route: { name: "identity" } });
    expect(await screen.findByText("Lumen Drift")).toBeVisible();
    expect(screen.getByText("Backed up")).toBeVisible();
    expect(screen.queryByRole("region", { name: "Recovery sheet" })).toBeNull();
  });
});
