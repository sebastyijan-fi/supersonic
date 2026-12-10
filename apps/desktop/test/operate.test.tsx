import { screen, within } from "@testing-library/react";
import { expect, it } from "vitest";

import { startApp } from "./app";

// A made-up server for the mock node to "run".
const MINE = `https://mine.example/s/${"b".repeat(64)}`;

it("run a server: pair as operator, say what it is, invite an artist, revoke", async () => {
  const app = await startApp({ route: { name: "operate" } });
  expect(await screen.findByRole("heading", { name: "Run a server" })).toBeVisible();

  // A wrong code says what to do about it; what was typed stays.
  await app.user.type(screen.getByLabelText("Server address"), MINE);
  await app.user.type(screen.getByLabelText("Operator code"), "0000-0000-0000");
  await app.user.click(screen.getByRole("button", { name: "Pair as operator" }));
  expect(await screen.findByText(/did not accept that code/)).toBeVisible();
  expect(screen.getByText(/supersonic operator reset/)).toBeVisible();
  expect(screen.getByLabelText("Server address")).toHaveValue(MINE);

  await app.user.clear(screen.getByLabelText("Operator code"));
  await app.user.type(screen.getByLabelText("Operator code"), "ABCD-EFGH-JKMN");
  await app.user.click(screen.getByRole("button", { name: "Pair as operator" }));
  expect(await screen.findByRole("heading", { name: "Your server" })).toBeVisible();
  expect(screen.getByText("mine.example")).toBeVisible();
  // Until it has a contact, it says what that costs.
  expect(await screen.findByText(/nothing will list it publicly/)).toBeVisible();

  // What it says of itself: a contact that is none is refused in words.
  await app.user.type(screen.getByLabelText("Name"), "Harbour Sounds");
  await app.user.type(screen.getByLabelText("Contact for notices"), "nobody");
  await app.user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText(/An email address, or a web address/)).toBeVisible();
  await app.user.clear(screen.getByLabelText("Contact for notices"));
  await app.user.type(screen.getByLabelText("Contact for notices"), "notices@mine.example");
  await app.user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByRole("heading", { name: "Harbour Sounds" })).toBeVisible();
  expect(screen.queryByText(/nothing will list it publicly/)).toBeNull();
  expect(screen.getByText("Saved.")).toBeVisible();

  // An invite: the link is shown once, with the token after the #.
  expect(screen.getByText("No invites yet.")).toBeVisible();
  await app.user.type(screen.getByLabelText("Who is it for?"), "Aava");
  await app.user.click(screen.getByRole("button", { name: "Create invite" }));
  const link = await screen.findByLabelText("Invite link");
  expect(link).toHaveTextContent(new RegExp(`^${MINE}#invite=[0-9a-f]{64}$`));
  const invites = screen.getByRole("list", { name: "Invites" });
  expect(within(invites).getByText("Aava")).toBeVisible();
  expect(within(invites).getByText(/open until/)).toBeVisible();
  await app.user.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.queryByLabelText("Invite link")).toBeNull();

  // Revoked, it is gone.
  await app.user.click(screen.getByRole("button", { name: "Revoke the invite Aava" }));
  expect(await screen.findByText("No invites yet.")).toBeVisible();

  // Whom it hosts.
  const artists = screen.getByRole("list", { name: "Artists on this server" });
  expect(within(artists).getByText(/2 of 2 releases stored/)).toBeVisible();

  // It is still there after going elsewhere and back.
  await app.user.click(screen.getByRole("link", { name: "Library" }));
  await app.user.click(screen.getByRole("link", { name: "Run a server" }));
  expect(await screen.findByRole("heading", { name: "Harbour Sounds" })).toBeVisible();
});
