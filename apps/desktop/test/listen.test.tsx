import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { startApp } from "./app";

describe("listening: keeping and finding, against the mock node", () => {
  it("keep: a release goes on the shelf and comes off again", async () => {
    const app = await startApp({ route: { name: "release", id: "static-shortwave" } });
    await app.user.click(await screen.findByRole("button", { name: "Keep" }));
    expect(await screen.findByRole("button", { name: "✓ Kept" })).toBeVisible();
    expect((await app.node.getLibrary()).keptReleases.map((release) => release.title)).toEqual([
      "Shortwave",
    ]);

    window.location.hash = "#/library";
    const kept = await screen.findByRole("list", { name: "Kept" });
    expect(within(kept).getByRole("link", { name: /Shortwave/ })).toBeVisible();

    await app.user.click(within(kept).getByRole("link", { name: /Shortwave/ }));
    await app.user.click(await screen.findByRole("button", { name: "✓ Kept" }));
    expect(await screen.findByRole("button", { name: "Keep" })).toBeVisible();
    expect((await app.node.getLibrary()).keptReleases).toEqual([]);
  });

  it("recently played: what was played shows on the shelf as cache", async () => {
    const app = await startApp({ route: { name: "release", id: "static-shortwave" } });
    await app.user.click(await screen.findByRole("button", { name: "Play Numbers Station" }));
    const player = screen.getByRole("contentinfo", { name: "Player" });
    await within(player).findByText("Numbers Station");
    await app.advance(60_000);
    window.location.hash = "#/library";
    const recent = await screen.findByRole("list", { name: "Recently played" });
    expect(within(recent).getByRole("link", { name: /Shortwave/ })).toBeVisible();
  });

  it("front page: what is new from artists followed, and what is out soon", async () => {
    const app = await startApp({ route: { name: "front" } });
    expect(await screen.findByRole("heading", { name: "Front page" })).toBeVisible();
    const before = await app.node.getFrontPage();
    // Aava and Kivi Kollektiv are backed up, which counts as following.
    const followed = await screen.findByRole("list", { name: "New from artists you follow" });
    expect(within(followed).getByRole("link", { name: /Tidelines/ })).toBeVisible();
    expect(before.fromArtists.some((release) => release.title === "Shortwave")).toBe(false);

    // Following Northern Static brings theirs in.
    window.location.hash = "#/artist/artist-static";
    await app.user.click(await screen.findByRole("button", { name: "Follow" }));
    expect(await screen.findByRole("button", { name: "✓ Following" })).toBeVisible();
    window.location.hash = "#/front";
    const now = await screen.findByRole("list", { name: "New from artists you follow" });
    expect(await within(now).findByRole("link", { name: /Shortwave/ })).toBeVisible();
  });

  it("search: follows what is typed, over everything known here", async () => {
    const app = await startApp();
    await app.user.type(await screen.findByRole("searchbox", { name: "Search" }), "short");
    const releases = await screen.findByRole("list", { name: "Releases found" });
    expect(within(releases).getByRole("link", { name: /Shortwave/ })).toBeVisible();
    // The page shows what the letters typed so far found until the
    // whole word's answer is in: "s" finds artists too.
    await waitFor(() => expect(screen.queryByRole("list", { name: "Artists found" })).toBeNull());

    // An artist by name; a track by title.
    await app.user.clear(screen.getByRole("searchbox", { name: "Search" }));
    await app.user.type(screen.getByRole("searchbox", { name: "Search" }), "aava");
    const artists = await screen.findByRole("list", { name: "Artists found" });
    expect(within(artists).getByRole("link", { name: "Aava" })).toBeVisible();

    await app.user.clear(screen.getByRole("searchbox", { name: "Search" }));
    await app.user.type(screen.getByRole("searchbox", { name: "Search" }), "zzzz");
    await waitFor(() => expect(screen.getByText(/Nothing found/)).toBeVisible());
  });
});
