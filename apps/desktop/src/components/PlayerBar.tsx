import { formatBytes, formatDuration, useNode, useNodeState } from "@supersonic/client-core";
import type { FetchProgress, Source } from "@supersonic/client-core";
import { Slider } from "radix-ui";
import { useState } from "react";

import { Artwork } from "./ui";

function sourceText(source: Source | null, fetch: FetchProgress | null): string {
  switch (source) {
    case "device":
      return "On this device";
    case "peer":
      return fetch && fetch.peers > 0
        ? `From ${fetch.peers} listeners' devices`
        : "From other listeners' devices";
    case "origin":
      return "From the artist's server";
    case null:
      return "";
  }
}

export function PlayerBar() {
  const node = useNode();
  const playback = useNodeState((state) => state.playback);
  const fetch = useNodeState((state) => state.fetch);
  // While the handle is being dragged, it shows where it is dragged to.
  const [dragging, setDragging] = useState<number | null>(null);
  const track = playback.track;
  const playing = playback.status === "playing" || playback.status === "loading";

  return (
    <footer className="player" aria-label="Player">
      <div className="player-track">
        {track ? (
          <>
            <Artwork src={track.artwork} size={44} title={track.releaseTitle} />
            <div>
              <div className="player-title">{track.title}</div>
              <div className="muted">
                {track.artistName} · {track.releaseTitle}
              </div>
            </div>
          </>
        ) : (
          <span className="muted">Nothing is playing</span>
        )}
      </div>

      <div className="player-middle">
        <div className="player-buttons">
          <button
            type="button"
            aria-label="Previous track"
            disabled={!track}
            onClick={() => void node.previousTrack()}
          >
            ⏮
          </button>
          <button
            type="button"
            className="primary"
            aria-label={playing ? "Pause" : "Play"}
            disabled={!track}
            onClick={() => void (playing ? node.pause() : node.resume())}
          >
            {playing ? "⏸" : "▶"}
          </button>
          <button
            type="button"
            aria-label="Next track"
            disabled={!playback.hasNext}
            onClick={() => void node.nextTrack()}
          >
            ⏭
          </button>
        </div>
        <div className="player-progress">
          <span className="time">{formatDuration(dragging ?? playback.positionMs)}</span>
          <Slider.Root
            className="slider"
            min={0}
            max={Math.max(1, track?.durationMs ?? 1)}
            step={1000}
            disabled={!track}
            value={[dragging ?? playback.positionMs]}
            onValueChange={([value]) => setDragging(value ?? 0)}
            onValueCommit={([value]) => {
              setDragging(null);
              void node.seek(value ?? 0);
            }}
          >
            <Slider.Track className="slider-track">
              <Slider.Range className="slider-range" />
            </Slider.Track>
            <Slider.Thumb className="slider-thumb" aria-label="Position in track" />
          </Slider.Root>
          <span className="time">{formatDuration(track?.durationMs ?? 0)}</span>
        </div>
      </div>

      <div className="player-side">
        <div className="source" role="status" aria-label="Where the audio comes from">
          {playback.status === "loading" ? "Starting… " : ""}
          {sourceText(playback.source, fetch)}
          {fetch && track && fetch.releaseId === track.releaseId ? (
            <span className="muted">
              {" "}
              ({formatBytes(fetch.bytesDone)} of {formatBytes(fetch.bytesTotal)})
            </span>
          ) : null}
        </div>
        <Slider.Root
          className="slider volume"
          min={0}
          max={100}
          value={[playback.volume]}
          onValueChange={([value]) => void node.setVolume(value ?? 0)}
        >
          <Slider.Track className="slider-track">
            <Slider.Range className="slider-range" />
          </Slider.Track>
          <Slider.Thumb className="slider-thumb" aria-label="Volume" />
        </Slider.Root>
      </div>
    </footer>
  );
}
