import { formatBytes, formatDuration, useNodeState, usePlayer } from "@supersonic/client-core";
import type { FetchProgress, Source } from "@supersonic/client-core";
import { Slider } from "radix-ui";
import { useState } from "react";

import { Artwork } from "./ui";

// Where the music comes from, in ordinary words. The mesh is here, and
// only here, unless someone asks for details.
const SOURCE: Record<Source, string> = {
  device: "From this computer",
  peer: "From a fan nearby",
  origin: "From the artist’s own server",
};

function detailsText(source: Source, fetch: FetchProgress | null): string {
  const progress = fetch
    ? `${formatBytes(fetch.bytesDone)} of ${formatBytes(fetch.bytesTotal)} received`
    : "all of it is here";
  switch (source) {
    case "device":
      return "Already on this computer; nothing is being fetched.";
    case "peer":
      return `${fetch?.peers ?? 0} listeners’ devices are sending it · ${progress}`;
    case "origin":
      return `No listener nearby has it, so the artist’s server sends it · ${progress}`;
  }
}

export function PlayerBar() {
  const player = usePlayer();
  const playback = useNodeState((state) => state.playback);
  const fetching = useNodeState((state) => state.fetch);
  // While the handle is being dragged, it shows where it is dragged to.
  const [dragging, setDragging] = useState<number | null>(null);
  const [details, setDetails] = useState(false);
  const track = playback.track;
  const playing = playback.status === "playing" || playback.status === "loading";
  const fetch = fetching && track && fetching.releaseId === track.releaseId ? fetching : null;

  return (
    <footer className="player" aria-label="Player">
      <div className="player-track">
        {track ? (
          <>
            <Artwork src={track.artwork} size={52} title={track.releaseTitle} />
            <div>
              <div className="player-title">{track.title}</div>
              <div className="muted">{track.artistName}</div>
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
            onClick={() => void player.previous()}
          >
            ⏮
          </button>
          <button
            type="button"
            className="primary"
            aria-label={playing ? "Pause" : "Play"}
            disabled={!track}
            onClick={() => void (playing ? player.pause() : player.resume())}
          >
            {playing ? "⏸" : "▶"}
          </button>
          <button
            type="button"
            aria-label="Next track"
            disabled={!playback.hasNext}
            onClick={() => void player.next()}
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
              void player.seek(value ?? 0);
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
        <div>
          <span className="source" role="status" aria-label="Where the music comes from">
            {playback.source ? SOURCE[playback.source] : ""}
          </span>
          {playback.source ? (
            <button
              type="button"
              className="link"
              aria-expanded={details}
              onClick={() => setDetails(!details)}
            >
              details
            </button>
          ) : null}
        </div>
        {details && playback.source ? (
          <div className="source-details">{detailsText(playback.source, fetch)}</div>
        ) : null}
        <Slider.Root
          className="slider volume"
          min={0}
          max={100}
          value={[playback.volume]}
          onValueChange={([value]) => void player.setVolume(value ?? 0)}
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
