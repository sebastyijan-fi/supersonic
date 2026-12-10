import { screen, within } from "@testing-library/react";
import { expect, it } from "vitest";

import { startApp } from "./app";

it("your page: a text, links by kind and gigs, saved and shown on the artist page", async () => {
  const app = await startApp({ start: "artist", route: { name: "page" } });
  expect(await screen.findByRole("heading", { name: "Your page" })).toBeVisible();
  // Nothing is asked for: an empty page is a page, and there is nothing to save.
  expect(await screen.findByLabelText("About you")).toHaveValue("");
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();

  await app.user.type(screen.getByLabelText("About you"), "Two lines.{Enter}From the harbour.");
  await app.user.click(screen.getByRole("button", { name: "Add a link" }));
  await app.user.type(screen.getByLabelText("Name, link 1"), "Shop");
  await app.user.type(screen.getByLabelText("Address, link 1"), "http://shop.example/me");
  await app.user.click(screen.getByRole("button", { name: "Add a link" }));
  await app.user.type(screen.getByLabelText("Name, link 2"), "Newsletter");
  await app.user.type(screen.getByLabelText("Address, link 2"), "https://letter.example/me");
  await app.user.selectOptions(screen.getByLabelText("Kind, link 2"), "social");

  // What cannot be published is said where it is, and nothing is lost.
  await app.user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("A web address that begins with https://.")).toBeVisible();
  expect(screen.getByLabelText("About you")).toHaveValue("Two lines.\nFrom the harbour.");
  await app.user.clear(screen.getByLabelText("Address, link 1"));
  await app.user.type(screen.getByLabelText("Address, link 1"), "https://shop.example/me");

  await app.user.click(screen.getByRole("button", { name: "Add a gig" }));
  await app.user.type(screen.getByLabelText("Day, gig 1"), "2099-03-14");
  await app.user.type(screen.getByLabelText("Venue, gig 1"), "Harbour Hall");
  await app.user.type(screen.getByLabelText("City, gig 1"), "Turku");
  await app.user.click(screen.getByRole("button", { name: "Add a gig" }));
  await app.user.type(screen.getByLabelText("Day, gig 2"), "2001-01-01");
  await app.user.type(screen.getByLabelText("Venue, gig 2"), "Long ago");

  await app.user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved.")).toBeVisible();
  expect(screen.getByText(/Public: saving signs this/)).toBeVisible();

  // As a listener sees it: the text, the gig still to come, and the
  // links in two groups.
  window.location.hash = "#/artist/artist-me";
  expect(await screen.findByRole("heading", { name: "Lumen Drift" })).toBeVisible();
  expect(await screen.findByText(/From the harbour\./)).toBeVisible();
  const gigs = await screen.findByRole("list", { name: "Gigs" });
  expect(within(gigs).getByText(/Harbour Hall, Turku/)).toBeVisible();
  expect(within(gigs).queryByText(/Long ago/)).toBeNull();
  const support = screen.getByRole("region", { name: "Support Lumen Drift" });
  expect(within(support).getByRole("button", { name: "Shop ↗" })).toBeVisible();
  const elsewhere = screen.getByRole("region", { name: "Lumen Drift elsewhere" });
  expect(within(elsewhere).getByRole("button", { name: "Newsletter ↗" })).toBeVisible();

  // The editor still has the old gig: the artist removes it.
  window.location.hash = "#/page";
  expect(await screen.findByLabelText("Venue, gig 2")).toHaveValue("Long ago");
  await app.user.click(screen.getByRole("button", { name: "Remove gig 2" }));
  await app.user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved.")).toBeVisible();
  expect(screen.queryByLabelText("Venue, gig 2")).toBeNull();
});

it("your page: a listener is told it is for artists", async () => {
  await startApp({ start: "listener", route: { name: "page" } });
  expect(await screen.findByText(/This is for artists/)).toBeVisible();
});
