// What the node says without being asked, kept where any screen can read
// it. Things asked for (the library, a release, limits) live in the query
// cache instead; see queries.tsx.
import { createStore, type StoreApi } from "zustand/vanilla";

import type {
  FetchProgress,
  NodeError,
  NodeEvent,
  PlaybackState,
  PublishProgress,
  PublishStage,
} from "./types";

/** The publish the user is watching. */
export type PublishRun =
  | { state: "running"; draftId: string; stage: PublishStage; percent: number }
  | { state: "done"; draftId: string; releaseId: string }
  | { state: "failed"; draftId: string; stage: PublishStage; error: NodeError };

export interface NodeState {
  playback: PlaybackState;
  /** The fetch feeding what is playing, while there is one. */
  fetch: FetchProgress | null;
  publish: PublishRun | null;
  apply(event: NodeEvent): void;
  setPlayback(playback: PlaybackState): void;
  clearPublish(): void;
}

export const STOPPED: PlaybackState = {
  status: "stopped",
  track: null,
  positionMs: 0,
  volume: 80,
  source: null,
  hasNext: false,
  hasPrevious: false,
};

function publishRun(progress: PublishProgress): PublishRun {
  return progress.stage === "done" && progress.releaseId
    ? { state: "done", draftId: progress.draftId, releaseId: progress.releaseId }
    : {
        state: "running",
        draftId: progress.draftId,
        stage: progress.stage,
        percent: progress.percent,
      };
}

export type NodeStore = StoreApi<NodeState>;

export function createNodeStore(): NodeStore {
  return createStore<NodeState>((set) => ({
    playback: STOPPED,
    fetch: null,
    publish: null,
    setPlayback: (playback) => set({ playback }),
    clearPublish: () => set({ publish: null }),
    apply: (event) => {
      switch (event.type) {
        case "playback":
          set({ playback: event.data });
          break;
        case "fetch":
          set({ fetch: event.data.bytesDone >= event.data.bytesTotal ? null : event.data });
          break;
        case "publishProgress":
          set({ publish: publishRun(event.data) });
          break;
        case "publishFailed":
          set({ publish: { state: "failed", ...event.data } });
          break;
        default:
          // Origin, sharing and library changes go to the query cache.
          break;
      }
    },
  }));
}
