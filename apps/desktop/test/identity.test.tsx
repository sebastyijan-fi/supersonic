import { screen, within } from "@testing-library/react";
import { expect, it } from "vitest";

import { startApp } from "./app";

it("identity: created, then a recovery-key backup that cannot be skipped", async () => {
  const app = await startApp({ start: "listener", route: { name: "publish" } });

  // Nothing to publish with yet.
  await app.user.click(await screen.findByRole("link", { name: "Create your artist identity" }));
  const create = await screen.findByRole("button", { name: "Create identity" });
  // Being an artist is opt-in: no studio menu until then.
  expect(screen.queryByRole("link", { name: "Your server" })).toBeNull();
  expect(screen.getByRole("link", { name: "Release your own music" })).toBeVisible();
  expect(create).toBeDisabled();
  await app.user.type(screen.getByLabelText("Artist name"), "Lumen Drift");
  await app.user.click(create);

  // The backup: a plain warning, the words, a QR code, a way to print.
  expect(await screen.findByRole("heading", { name: "Write down your backup words" })).toBeVisible();
  expect(
    screen.getByText("Losing or leaking your backup words ends this artist identity."),
  ).toBeVisible();
  const sheet = screen.getByRole("region", { name: "Backup sheet" });
  const words = within(sheet)
    .getAllByRole("listitem")
    .map((item) => item.textContent ?? "");
  expect(words).toHaveLength(12);
  expect(within(sheet).getByTitle("Backup words as a QR code")).toBeVisible();
  expect(screen.getByRole("button", { name: "Print this page" })).toBeVisible();

  // It cannot be skipped: there is no way out of this screen, by menu
  // or by address, and the node refuses to publish.
  expect(screen.queryByRole("navigation")).toBeNull();
  window.location.hash = "#/publish";
  await app.pull();
  expect(screen.getByRole("heading", { name: "Write down your backup words" })).toBeVisible();
  expect(screen.queryByRole("heading", { name: "Publish a release" })).toBeNull();
  await expect(
    app.node.createDraft({
      title: "x",
      kind: "single",
      credits: [],
      releaseAt: null,
      artworkPath: null,
      tracks: [],
    }),
  ).rejects.toEqual({ kind: "backupRequired" });

  // Nor by clicking through: the box has to be ticked, and the words
  // have to be right.
  const next = screen.getByRole("button", { name: "Continue" });
  expect(next).toBeDisabled();
  await app.user.click(screen.getByRole("checkbox"));
  await app.user.click(next);
  expect(await screen.findByRole("heading", { name: "Check your backup" })).toBeVisible();
  // The key is no longer on screen while it is being asked for.
  expect(screen.queryByRole("region", { name: "Backup sheet" })).toBeNull();

  await app.user.type(screen.getByLabelText("Word 3"), "wrong");
  await app.user.type(screen.getByLabelText("Word 7"), "wrong");
  await app.user.type(screen.getByLabelText("Word 11"), "wrong");
  await app.user.click(screen.getByRole("button", { name: "Confirm backup" }));
  expect(await screen.findByText(/Those are not the right words/)).toBeVisible();
  expect(screen.queryByRole("navigation")).toBeNull();

  for (const position of [3, 7, 11]) {
    const field = screen.getByLabelText(`Word ${position}`);
    await app.user.clear(field);
    await app.user.type(field, words[position - 1]!);
  }
  await app.user.click(screen.getByRole("button", { name: "Confirm backup" }));

  // Done: the app is back, publishing is open, the key is not shown
  // again.
  expect(await screen.findByRole("navigation", { name: "Main" })).toBeVisible();
  expect(await screen.findByRole("heading", { name: "Publish a release" })).toBeVisible();
  expect(screen.getByRole("link", { name: "Your server" })).toBeVisible();
  await expect(app.node.exportRecoveryBackup()).rejects.toMatchObject({ kind: "busy" });
  expect(await app.node.getIdentity()).toMatchObject({ exists: true, backupConfirmed: true });
});
