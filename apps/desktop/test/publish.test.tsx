import { screen, within } from "@testing-library/react";
import { expect, it } from "vitest";

import { startApp } from "./app";

async function fillIn(app: Awaited<ReturnType<typeof startApp>>) {
  await app.user.click(await screen.findByRole("button", { name: "Choose audio files" }));
  await app.user.click(screen.getByRole("button", { name: "Choose cover art" }));
  expect(await screen.findByText("cover.png")).toBeVisible();
  // Titles are guessed from the file names.
  expect(screen.getByLabelText("Title of track 1")).toHaveValue("Harbour");
  expect(screen.getByLabelText("Title of track 2")).toHaveValue("Breakwater");
}

it("publish: from files to a release, stage by stage", async () => {
  const app = await startApp({ route: { name: "publish" } });
  await fillIn(app);

  // Review refuses what is incomplete, and says where.
  await app.user.click(screen.getByRole("button", { name: "Review" }));
  expect(await screen.findByText("Give the release a title.")).toBeVisible();
  await app.user.type(screen.getByLabelText("Title"), "Harbour");
  await app.user.selectOptions(screen.getByLabelText("Type"), "EP");

  // Track order is the artist's to set.
  await app.user.click(screen.getByRole("button", { name: "Move Breakwater up" }));
  expect(screen.getByLabelText("Title of track 1")).toHaveValue("Breakwater");
  await app.user.click(screen.getByRole("button", { name: "Add a credit" }));
  await app.user.type(screen.getByLabelText("Name, credit 1"), "Lumen Drift");
  await app.user.type(screen.getByLabelText("Role, credit 1"), "everything");

  await app.user.click(screen.getByRole("button", { name: "Review" }));
  expect(await screen.findByRole("heading", { name: "Review" })).toBeVisible();
  expect(screen.getByText("As soon as it is published")).toBeVisible();
  expect(screen.getByText("Lumen Drift: everything")).toBeVisible();

  await app.user.click(screen.getByRole("button", { name: "Publish" }));
  const stages = await screen.findByRole("list", { name: "Publishing stages" });
  const current = () => within(stages).getByRole("listitem", { current: "step" });

  await app.advance(250);
  expect(current()).toHaveTextContent("Encoding");
  expect(within(current()).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "8");
  await app.advance(3000);
  expect(current()).toHaveTextContent("Hashing");
  await app.advance(1000);
  expect(current()).toHaveTextContent("Signing on this computer");
  await app.advance(500);
  expect(current()).toHaveTextContent("Sending to your server");
  expect(within(stages).getByText("Encoding ✓")).toBeVisible();
  await app.advance(3000);

  expect(await screen.findByText("Published. Your server has it, signed by you.")).toBeVisible();
  await app.user.click(screen.getByRole("link", { name: "Open the release" }));
  expect(await screen.findByRole("heading", { name: "Harbour" })).toBeVisible();
  const rows = screen.getAllByRole("row");
  expect(rows[0]).toHaveTextContent("01Breakwater");
  expect(rows[1]).toHaveTextContent("02Harbour");

  await app.user.click(screen.getByRole("link", { name: "Library" }));
  const own = await screen.findByRole("list", { name: "Your releases" });
  expect(within(own).getByRole("link", { name: /Harbour/ })).toBeVisible();
});

it("publish: warns when the server is away before the release date, and survives a failed push", async () => {
  const app = await startApp({ route: { name: "publish" } });
  await fillIn(app);
  await app.user.type(screen.getByLabelText("Title"), "Harbour");
  await app.user.type(
    screen.getByLabelText("Out on (leave empty to release now)"),
    "2030-06-01T09:00",
  );

  // The fake server goes silent at 50 s: the warning names the date.
  await app.advance(51_000);
  expect(screen.getByText(/is not answering\. Make sure it is back before .*2030/)).toBeVisible();
  await app.advance(10_000);
  expect(screen.queryByText(/is not answering/)).toBeNull();

  // Published at 104 s, it reaches the push while the server is away
  // again (110 s to 120 s).
  await app.advance(43_000);
  await app.user.click(screen.getByRole("button", { name: "Review" }));
  await app.user.click(await screen.findByRole("button", { name: "Publish" }));
  // Publishing has begun before time passes: otherwise the clock can
  // run past the moment this test is about before the node is asked.
  await screen.findByRole("list", { name: "Publishing stages" });
  await app.advance(7000);
  expect(await screen.findByText(/Publishing stopped while sending to your server/)).toBeVisible();
  expect(screen.getByText(/Nothing was released\. Your draft is kept\./)).toBeVisible();

  // Back to the review, which now carries the warning; then it goes
  // through once the server is back.
  await app.user.click(screen.getByRole("button", { name: "Back to review" }));
  expect(await screen.findByRole("heading", { name: "Review" })).toBeVisible();
  expect(screen.getByText(/is not answering/)).toBeVisible();
  await app.advance(10_000);
  await app.user.click(screen.getByRole("button", { name: "Publish" }));
  await screen.findByRole("list", { name: "Publishing stages" });
  await app.advance(8000);
  expect(await screen.findByText("Published. Your server has it, signed by you.")).toBeVisible();
  const library = await app.node.getLibrary();
  expect(library.ownReleases.map((release) => release.state)).toEqual([
    "live",
    "scheduled",
    "scheduled",
  ]);
});

it("publish: a folder fills in the title, the tracks in order and the cover", async () => {
  const app = await startApp({ route: { name: "publish" } });
  await app.user.click(await screen.findByRole("button", { name: "Choose a folder" }));
  expect(await screen.findByDisplayValue("Night Ferry")).toBeVisible();
  for (const title of ["Harbour", "Breakwater", "Low Water", "Slack Tide"]) {
    expect(screen.getByDisplayValue(title)).toBeVisible();
  }
  expect(screen.getByText(/cover\.png/)).toBeVisible();
  // What is not lossless is left out, and said.
  expect(screen.getByText(/Left out, because it is not lossless: demo\.mp3/)).toBeVisible();
  // It goes on to the review like anything typed in.
  await app.user.click(screen.getByRole("button", { name: "Review" }));
  expect(await screen.findByRole("heading", { name: "Review" })).toBeVisible();
  expect(screen.getByText("Night Ferry")).toBeVisible();
});

it("your server: an artist joins with an invite link", async () => {
  const app = await startApp({ route: { name: "server" } });
  await app.user.click(await screen.findByRole("button", { name: "Unpair this server" }));
  await app.user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Unpair" }));
  const server = `https://mine.example/s/${"b".repeat(64)}`;
  const field = await screen.findByLabelText("Invite link");

  // A server's plain link is no invite; a used invite says so.
  await app.user.type(field, server);
  await app.user.click(screen.getByRole("button", { name: "Join" }));
  expect(await screen.findByText(/This is not an invite link/)).toBeVisible();
  await app.user.clear(field);
  await app.user.type(field, `${server}#invite=${"0".repeat(64)}`);
  await app.user.click(screen.getByRole("button", { name: "Join" }));
  expect(await screen.findByText(/That invite cannot be used/)).toBeVisible();
  expect(screen.getByText(/never\s+leave this computer/)).toBeVisible();

  await app.user.clear(field);
  await app.user.type(field, `${server}#invite=${"ab".repeat(32)}`);
  await app.user.click(screen.getByRole("button", { name: "Join" }));
  expect(await screen.findByRole("button", { name: "Unpair this server" })).toBeVisible();
});

it("publish: without a paired server it says so and does not go ahead", async () => {
  const app = await startApp({ route: { name: "server" } });
  await app.user.click(await screen.findByRole("button", { name: "Unpair this server" }));
  await app.user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Unpair" }));
  await screen.findByLabelText("Pairing code");
  window.location.hash = "#/publish";
  expect(await screen.findByText(/No server is paired/)).toBeVisible();
  await fillIn(app);
  await app.user.type(screen.getByLabelText("Title"), "Harbour");
  await app.user.click(screen.getByRole("button", { name: "Review" }));
  expect(await screen.findByRole("heading", { name: "Review" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Publish" })).toBeDisabled();
});
