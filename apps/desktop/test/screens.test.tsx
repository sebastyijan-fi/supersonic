import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { opened, startApp } from "./app";

describe("each screen, against the mock node", () => {
  it("library: own releases as covers, and what is on this computer", async () => {
    await startApp();
    const own = await screen.findByRole("list", { name: "Your releases" });
    expect(within(own).getByRole("link", { name: /Night Ferry/ })).toBeVisible();
    // What is not out yet is not in the library.
    expect(within(own).queryByRole("link", { name: /Landfall/ })).toBeNull();
    const held = screen.getByRole("list", { name: "On this computer" });
    expect(await within(held).findByRole("link", { name: "Tidelines" })).toBeVisible();
    // A backed-up artist's release shows even before any of it is here.
    expect(within(held).getByRole("button", { name: "Play First Frost" })).toBeDisabled();
    // The mesh, kept quiet: one line and one small box.
    expect(await screen.findByText("Online · sharing with listeners nearby")).toBeVisible();
    const box = screen.getByRole("complementary", { name: "Sharing" });
    expect(box).toHaveTextContent("3.2 GB of 50.0 GB this month · Wi-Fi only");
  });

  it("backed up: the artists, and stopping", async () => {
    const app = await startApp({ route: { name: "backed-up" } });
    await app.user.click(await screen.findByRole("button", { name: "Stop backing up Aava" }));
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Stop backing up Aava" })).toBeNull(),
    );
    expect(screen.getByRole("button", { name: "Stop backing up Kivi Kollektiv" })).toBeVisible();
  });

  it("out soon: what is announced, with its date", async () => {
    await startApp({ route: { name: "out-soon" } });
    expect(await screen.findByRole("link", { name: "Landfall" })).toBeVisible();
    expect(screen.getByText(/^Out Jan 15, 2027$/)).toBeVisible();
  });

  it("artists, and an artist's own page with safe support links only", async () => {
    const app = await startApp({ route: { name: "artists" } });
    await app.user.click(await screen.findByRole("link", { name: "Aava" }));
    expect(await screen.findByRole("heading", { name: "Aava" })).toBeVisible();
    expect(screen.getByText(/slow songs about the sea/)).toBeVisible();
    const releases = screen.getByRole("list", { name: "Releases by Aava" });
    expect(within(releases).getAllByRole("listitem")).toHaveLength(2);

    // Removing their music from this computer also ends the backup.
    expect(screen.getByRole("button", { name: /Backing up this artist/ })).toBeVisible();
    await app.user.click(screen.getByRole("button", { name: /Remove from this computer \(/ }));
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /Remove from this computer/ })).toBeNull(),
    );
    expect(screen.getByRole("button", { name: "Back up this artist" })).toBeVisible();
    expect((await app.node.getArtist("artist-aava")).summary.heldBytes).toBe(0);

    // Support links open in the browser, never inside the app.
    await app.user.click(screen.getByRole("button", { name: "Merch ↗" }));
    expect(opened).toEqual(["https://example.com/aava/merch"]);

    // An artist can put anything in a link. Only https is offered.
    window.location.hash = "#/artist/artist-static";
    expect(await screen.findByRole("heading", { name: "Northern Static" })).toBeVisible();
    expect(screen.queryByRole("button", { name: /Tip jar/ })).toBeNull();
    expect(screen.queryByRole("heading", { name: /Support/ })).toBeNull();
  });

  it("release page and player: play, see where it comes from, back the artist up", async () => {
    const app = await startApp({ route: { name: "release", id: "static-shortwave" } });
    expect(await screen.findByRole("heading", { name: "Shortwave" })).toBeVisible();
    expect(screen.getByRole("img", { name: "Cover of Shortwave" })).toBeVisible();
    expect(screen.getByText("3 tracks · 11 min")).toBeVisible();
    expect(screen.getByText("Out now")).toBeVisible();
    expect(screen.getAllByRole("row")).toHaveLength(3);

    const pin = screen.getByRole("button", { name: "Back up this artist" });
    expect(pin).toHaveAttribute("aria-pressed", "false");
    await app.user.click(pin);
    expect(await screen.findByRole("button", { name: /Backing up this artist/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // A track that is not here comes from the artist's server, said in
    // ordinary words; the numbers are behind "details".
    const player = screen.getByRole("contentinfo", { name: "Player" });
    expect(within(player).getByText("Nothing is playing")).toBeVisible();
    await app.user.click(screen.getByRole("button", { name: "Play Numbers Station" }));
    await within(player).findByText("Numbers Station");
    await app.advance(1000);
    expect(within(player).getByText("Numbers Station")).toBeVisible();
    expect(screen.getByText("Now playing")).toBeVisible();
    const source = within(player).getByRole("status", { name: "Where the music comes from" });
    expect(source).toHaveTextContent("From the artist’s own server");
    expect(within(player).queryByText(/MB/)).toBeNull();
    await app.user.click(within(player).getByRole("button", { name: "details" }));
    expect(within(player).getByText(/of 4\.2 MB received/)).toBeVisible();

    // Once it has all arrived it plays from this computer.
    await app.advance(6000);
    expect(source).toHaveTextContent("From this computer");
    expect(within(player).getByText("0:06")).toBeVisible();

    await app.user.click(within(player).getByRole("button", { name: "Pause" }));
    expect(await within(player).findByRole("button", { name: "Play" })).toBeVisible();
    await app.user.click(within(player).getByRole("button", { name: "Next track" }));
    expect(await within(player).findByText("Sign-off")).toBeVisible();
    expect(within(player).getByRole("button", { name: "Next track" })).toBeDisabled();
  });

  it("release page: liner notes, support links and more from the artist", async () => {
    const app = await startApp({ route: { name: "release", id: "aava-tidelines" } });
    expect(await screen.findByText(/Songs for low tide/)).toBeVisible();
    expect(screen.getByText(/Recorded over one long winter/)).toBeVisible();
    expect(screen.getByRole("button", { name: "Bandcamp ↗" })).toBeVisible();
    const more = screen.getByRole("list", { name: "More from Aava" });
    expect(within(more).getByRole("link", { name: /First Frost/ })).toBeVisible();
    await app.user.click(screen.getByRole("link", { name: "Aava ↗" }));
    expect(await screen.findByRole("heading", { name: "Aava" })).toBeVisible();
  });

  it("player: music from other listeners is 'from a fan nearby'", async () => {
    const app = await startApp({ route: { name: "release", id: "aava-first-frost" } });
    await app.user.click(await screen.findByRole("button", { name: "Play First Frost" }));
    const player = screen.getByRole("contentinfo", { name: "Player" });
    // The player answers the click at once; then time passes.
    await within(player).findByText("First Frost");
    await app.advance(500);
    expect(within(player).getByRole("status")).toHaveTextContent("From a fan nearby");
    await app.user.click(within(player).getByRole("button", { name: "details" }));
    expect(within(player).getByText(/3 listeners’ devices are sending it/)).toBeVisible();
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
    expect(screen.getByText("Sharing paused · quiet hours")).toBeVisible();
    expect(screen.getByText(/of 40\.0 GB/)).toBeVisible();
    expect(await app.node.getSharingLimits()).toEqual({
      storageCapBytes: 40e9,
      monthlyUploadCapBytes: 50e9,
      wifiOnly: true,
      quietHours: { startMinute: 660, endMinute: 780 },
    });
    // Sound quality.
    const saver = screen.getByRole("switch", { name: /Data saver/ });
    expect(saver).not.toBeChecked();
    await app.user.click(saver);
    await waitFor(() => expect(saver).toBeChecked());
    expect(await app.node.getQuality()).toBe("dataSaver");
  });

  it("backup words: an artist who has written them down is not shown them", async () => {
    await startApp({ route: { name: "identity" } });
    expect(await screen.findByText("Lumen Drift")).toBeVisible();
    expect(screen.getByText("Written down and checked")).toBeVisible();
    expect(screen.queryByRole("region", { name: "Backup sheet" })).toBeNull();
  });
});
