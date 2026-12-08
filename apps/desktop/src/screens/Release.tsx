import {
  describeError,
  formatBytes,
  formatDate,
  formatDuration,
  useNode,
  useNodeState,
  usePinArtist,
  useRelease,
} from "@supersonic/client-core";
import { useState } from "react";

import { Artwork, Loading, Notice } from "../components/ui";
import { href } from "../router";

const KIND = { single: "Single", ep: "EP", album: "Album" } as const;

export function Release(props: { id: string }) {
  const node = useNode();
  const release = useRelease(props.id);
  const pin = usePinArtist();
  const playing = useNodeState((state) => state.playback.track);
  const [error, setError] = useState<string | null>(null);
  if (!release.data) return <Loading error={release.error} />;
  const { summary, tracks, credits, sizeBytes, artistPinned } = release.data;

  const play = (index: number) => {
    setError(null);
    node.play(summary.id, index).catch((thrown: unknown) => setError(describeError(thrown)));
  };

  return (
    <article className="release">
      <p>
        <a href={href({ name: "library" })}>← Library</a>
      </p>
      <header className="release-head">
        <Artwork src={summary.artwork} size={180} title={summary.title} />
        <div>
          <h1>{summary.title}</h1>
          <p>{summary.artistName}</p>
          <p className="muted">
            {KIND[summary.kind]} ·{" "}
            {summary.state === "scheduled" ? "Out on " : "Released "}
            {formatDate(summary.releaseAt)} · {formatBytes(sizeBytes)}
          </p>
          <div className="actions">
            <button type="button" className="primary" onClick={() => play(0)}>
              ▶ Play
            </button>
            {summary.own ? null : (
              <button
                type="button"
                aria-pressed={artistPinned}
                onClick={() => pin.mutate({ artistId: summary.artistId, pinned: !artistPinned })}
              >
                {artistPinned ? "✓ Backing up this artist" : "Back up this artist"}
              </button>
            )}
          </div>
          {summary.own ? null : (
            <p className="muted small">
              Backing up keeps everything {summary.artistName} releases on this device and serves
              it to other listeners, within your sharing limits.
            </p>
          )}
        </div>
      </header>

      {error ? <Notice kind="error">{error}</Notice> : null}

      <table className="tracks">
        <caption className="visually-hidden">Tracks</caption>
        <thead>
          <tr>
            <th scope="col">#</th>
            <th scope="col">Title</th>
            <th scope="col">Length</th>
            <th scope="col">On this device</th>
            <th scope="col">
              <span className="visually-hidden">Play</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {tracks.map((track) => {
            const current =
              playing?.releaseId === summary.id && playing.trackIndex === track.index;
            return (
              <tr key={track.index} aria-current={current ? "true" : undefined}>
                <td>{track.index + 1}</td>
                <td>{track.title}</td>
                <td>{formatDuration(track.durationMs)}</td>
                <td>{track.held ? "Yes" : "No"}</td>
                <td>
                  <button
                    type="button"
                    aria-label={`Play ${track.title}`}
                    onClick={() => play(track.index)}
                  >
                    ▶
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>

      {credits.length > 0 ? (
        <section aria-labelledby="credits">
          <h2 id="credits">Credits</h2>
          <ul>
            {credits.map((credit, index) => (
              <li key={index}>
                {credit.name}: {credit.role}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </article>
  );
}
