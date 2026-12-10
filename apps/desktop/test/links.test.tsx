import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { startApp } from "./app";

// The mock node's made-up server and ids (apps/desktop/backend/src/mock.rs).
const MUSIC = `https://music.example/s/${"a".repeat(64)}`;
const AAVA = "a0".repeat(32);
const TIDELINES = "e0".repeat(16);
const SHORTWAVE = `${"a2".repeat(32)}/${"e3".repeat(16)}`;

async function paste(app: Awaited<ReturnType<typeof startApp>>, link: string) {
  const field = await screen.findByLabelText("Paste a link");
  await app.user.clear(field);
  await app.user.type(field, link);
  await app.user.click(screen.getByRole("button", { name: "Open" }));
}

describe("links, against the mock node", () => {
  it("a release link opens the release's page", async () => {
    const app = await startApp();
    await paste(app, `${MUSIC}/${AAVA}/${TIDELINES}`);
    expect(await screen.findByRole("heading", { name: "Tidelines" })).toBeVisible();
    expect(window.location.hash).toBe("#/release/aava-tidelines");
  });

  it("a server's link opens the server, which can be added and removed", async () => {
    const app = await startApp();
    expect(await screen.findByText(/No servers yet/)).toBeVisible();
    expect(screen.queryByRole("heading", { name: "From your servers" })).toBeNull();

    // As somebody might paste it: capitals, a trailing slash.
    await paste(app, `HTTPS://Music.Example/s/${"A".repeat(64)}/`);
    expect(await screen.findByRole("heading", { name: "music.example" })).toBeVisible();
    expect(screen.getByText("2 artists")).toBeVisible();
    expect(screen.getByText("3 releases")).toBeVisible();
    const listed = screen.getByRole("list", { name: "Releases on music.example" });
    expect(within(listed).getAllByRole("listitem")).toHaveLength(3);
    expect(within(listed).getByRole("link", { name: /Granite Sessions/ })).toBeVisible();

    await app.user.click(screen.getByRole("button", { name: "Copy link" }));
    expect(await screen.findByText("Copied.")).toBeVisible();
    expect(await navigator.clipboard.readText()).toBe(MUSIC);

    // Opening kept nothing; adding does.
    expect((await app.node.getLibrary()).servers).toEqual([]);
    await app.user.click(screen.getByRole("button", { name: "Add this server" }));
    expect(await screen.findByRole("button", { name: "Remove server" })).toBeVisible();
    expect(screen.getByText("Added")).toBeVisible();

    window.location.hash = "#/library";
    const servers = await screen.findByRole("list", { name: "Servers" });
    expect(within(servers).getByText("3 releases")).toBeVisible();
    const from = screen.getByRole("list", { name: "From your servers" });
    expect(within(from).getByRole("link", { name: /First Frost/ })).toBeVisible();
    expect(within(from).getAllByRole("listitem")).toHaveLength(3);

    await app.user.click(within(servers).getByRole("link", { name: "music.example" }));
    await app.user.click(await screen.findByRole("button", { name: "Remove server" }));
    expect(await screen.findByRole("button", { name: "Add this server" })).toBeVisible();
    window.location.hash = "#/library";
    expect(await screen.findByText(/No servers yet/)).toBeVisible();
    expect(screen.queryByRole("list", { name: "From your servers" })).toBeNull();
  });

  it("a server's page says what the server says of itself, and where it is", async () => {
    const app = await startApp();
    await paste(app, MUSIC);
    expect(await screen.findByText(/Mostly tape hiss/)).toBeVisible();
    expect(screen.getByText(/^notices@/)).toBeVisible();
  });

  it("a link that is not one, or leads nowhere, says so in words", async () => {
    const app = await startApp();
    await paste(app, "music.example/tidelines");
    expect(await screen.findByRole("alert")).toHaveTextContent("A link begins with https://.");
    // Still on the library, with what was pasted there to correct.
    expect(screen.getByLabelText("Paste a link")).toHaveValue("music.example/tidelines");

    await paste(app, "https://music.example/about");
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent("This is not a Supersonic link."),
    );
    // A server nobody answers for.
    await paste(app, `https://nowhere.example/s/${"c".repeat(64)}`);
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent("That server is not answering."),
    );
    // A release the server does not list.
    await paste(app, `${MUSIC}/${SHORTWAVE}`);
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent(
        "That server does not list this release.",
      ),
    );
    expect(window.location.hash).toBe("#/library");
  });
});
