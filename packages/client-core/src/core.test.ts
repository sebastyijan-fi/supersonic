import { describe, expect, it } from "vitest";

import {
  checkDraft,
  checkLimits,
  createNodeStore,
  describeError,
  describeLinkError,
  formatBytes,
  formatDuration,
  formatMinuteOfDay,
  isNodeError,
  normalizePairingCode,
  parseMinuteOfDay,
  safeUrl,
  titleFromPath,
} from "./index";

describe("formats", () => {
  it("writes bytes, durations and times of day", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(3_200_000_000)).toBe("3.2 GB");
    expect(formatBytes(250_000_000_000)).toBe("250 GB");
    expect(formatDuration(187_900)).toBe("3:07");
    expect(formatMinuteOfDay(450)).toBe("07:30");
    expect(parseMinuteOfDay("07:30")).toBe(450);
    expect(parseMinuteOfDay("24:00")).toBeNull();
    expect(parseMinuteOfDay("soon")).toBeNull();
  });
});

describe("validation", () => {
  it("guesses a title from a file name", () => {
    expect(titleFromPath("/music/album/03 - Salt Road.flac")).toBe("Salt Road");
    expect(titleFromPath("C:\\music\\Harbour.wav")).toBe("Harbour");
  });

  it("says what a draft lacks", () => {
    const fields = checkDraft({
      title: " ",
      kind: "single",
      credits: [],
      releaseAt: null,
      artworkPath: "cover.gif",
      tracks: [{ path: "a.mp3", title: "" }],
    }).map((problem) => problem.field);
    expect(fields).toEqual(["title", "artwork", "tracks.0", "tracks.0"]);
  });

  it("reads pairing codes as people type them", () => {
    expect(normalizePairingCode(" abcd-1234 ")).toBe("ABCD-1234");
    expect(normalizePairingCode("abcd1234")).toBe("ABCD-1234");
    expect(normalizePairingCode("abc")).toBeNull();
  });

  it("opens only https addresses", () => {
    expect(safeUrl("https://example.com/shop")).toBe("https://example.com/shop");
    expect(safeUrl("http://example.com")).toBeNull();
    expect(safeUrl("javascript:alert(1)")).toBeNull();
    expect(safeUrl("file:///etc/passwd")).toBeNull();
    expect(safeUrl("not an address")).toBeNull();
  });

  it("checks limits", () => {
    const limits = {
      storageCapBytes: 5,
      monthlyUploadCapBytes: Number.NaN,
      wifiOnly: true,
      quietHours: { startMinute: 60, endMinute: 60 },
    };
    expect(checkLimits(limits)).toHaveLength(3);
  });
});

describe("errors", () => {
  it("tells the node's errors from other failures", () => {
    expect(isNodeError({ kind: "originOffline" })).toBe(true);
    expect(isNodeError(new Error("ipc"))).toBe(false);
    expect(describeError({ kind: "busy", what: "publishing" })).toBe("Not now: publishing.");
    expect(describeError(new Error("ipc"))).toBe("ipc");
    const notALink = { kind: "notALink", message: "a link begins with https://" };
    expect(isNodeError(notALink)).toBe(true);
    expect(describeError(notALink)).toBe("A link begins with https://.");
    // Pasting a link, the server that is silent is not the user's own.
    expect(describeError({ kind: "originOffline" })).toBe("Your server is not answering.");
    expect(describeLinkError({ kind: "originOffline" })).toMatch(/^That server is not answering/);
  });
});

describe("store", () => {
  it("follows a publish to its end", () => {
    const store = createNodeStore();
    store.getState().apply({
      type: "publishProgress",
      data: { draftId: "d", stage: "hashing", percent: 40, releaseId: null },
    });
    expect(store.getState().publish).toEqual({
      state: "running",
      draftId: "d",
      stage: "hashing",
      percent: 40,
    });
    store.getState().apply({
      type: "publishFailed",
      data: { draftId: "d", stage: "pushing", error: { kind: "originOffline" } },
    });
    expect(store.getState().publish?.state).toBe("failed");
    store.getState().apply({
      type: "publishProgress",
      data: { draftId: "d", stage: "done", percent: 100, releaseId: "r" },
    });
    expect(store.getState().publish).toEqual({ state: "done", draftId: "d", releaseId: "r" });
  });

  it("forgets a fetch that has finished", () => {
    const store = createNodeStore();
    const fetch = {
      releaseId: "r",
      trackIndex: 0,
      bytesDone: 1,
      bytesTotal: 2,
      source: "peer" as const,
      peers: 3,
    };
    store.getState().apply({ type: "fetch", data: fetch });
    expect(store.getState().fetch).toEqual(fetch);
    store.getState().apply({ type: "fetch", data: { ...fetch, bytesDone: 2 } });
    expect(store.getState().fetch).toBeNull();
  });
});
