import {
  describeError,
  formatBytes,
  formatDate,
  formatDuration,
  formatMinutes,
  useNodeState,
  useKeepRelease,
  usePinArtist,
  useRemoveFromDevice,
  usePlayer,
  useRelease,
} from "@supersonic/client-core";
import { useState } from "react";

import { Artwork, Crate, kindName, Loading, Notice, SupportLinks } from "../components/ui";
import { href } from "../router";

export function Release(props: { id: string }) {
  const player = usePlayer();
  const release = useRelease(props.id);
  const pin = usePinArtist();
  const remove = useRemoveFromDevice();
  const keep = useKeepRelease();
  const playing = useNodeState((state) => state.playback.track);
  const [error, setError] = useState<string | null>(null);
  if (!release.data) return <Loading error={release.error} />;
  const { summary, tracks, credits, sizeBytes, artistPinned } = release.data;
  const { description, linerNotes, supportLinks, moreFromArtist } = release.data;
  const length = tracks.reduce((sum, track) => sum + track.durationMs, 0);
  const held = tracks.filter((track) => track.held).length;

  const play = (index: number) => {
    setError(null);
    player.play(summary.id, index).catch((thrown: unknown) => setError(describeError(thrown)));
  };

  return (
    <article className="release">
      <header className="release-head">
        <div className="cover-big">
          <Artwork src={summary.artwork} size={300} title={summary.title} />
        </div>
        <div>
          <div className="tags">
            <span className="tag">{kindName(summary.kind)}</span>
            <span className="tag">
              {tracks.length} {tracks.length === 1 ? "track" : "tracks"} · {formatMinutes(length)}
            </span>
            <span className="tag solid">
              {summary.state === "scheduled" ? `Out ${formatDate(summary.releaseAt)}` : "Out now"}
            </span>
          </div>
          <h1>{summary.title}</h1>
          <a className="artist-link" href={href({ name: "artist", id: summary.artistId })}>
            {summary.artistName} ↗
          </a>
          {description ? <p className="lede">{description}</p> : null}
          <div className="actions">
            <button type="button" className="primary" onClick={() => play(0)}>
              ▶ Play {kindName(summary.kind).toLowerCase()}
            </button>
            {summary.own || summary.state === "scheduled" ? null : (
              <button
                type="button"
                aria-pressed={summary.kept}
                disabled={keep.isPending}
                onClick={() => keep.mutate({ releaseId: summary.id, kept: !summary.kept })}
              >
                {summary.kept ? "✓ Kept" : "Keep"}
              </button>
            )}
            {summary.own ? null : (
              <button
                type="button"
                aria-pressed={artistPinned}
                onClick={() => pin.mutate({ artistId: summary.artistId, pinned: !artistPinned })}
              >
                {artistPinned ? "✓ Backing up this artist" : "Back up this artist"}
              </button>
            )}
            {summary.own || artistPinned || held === 0 ? null : (
              <button
                type="button"
                disabled={remove.isPending}
                onClick={() => remove.mutate({ releaseId: summary.id })}
              >
                Remove from this computer
              </button>
            )}
          </div>
          {summary.own ? null : (
            <p className="muted small">
              Backing up keeps {summary.artistName} playable for everyone, even when their own
              server is offline.
            </p>
          )}
        </div>
      </header>

      {error ? <Notice kind="error">{error}</Notice> : null}
      {remove.error ? <Notice kind="error">{describeError(remove.error)}</Notice> : null}

      <div className="release-body">
        <div>
          <table className="tracks">
            <caption className="visually-hidden">Tracks</caption>
            <tbody>
              {tracks.map((track) => {
                const current =
                  playing?.releaseId === summary.id && playing.trackIndex === track.index;
                return (
                  <tr key={track.index} aria-current={current ? "true" : undefined}>
                    <td>
                      <button
                        type="button"
                        aria-label={`Play ${track.title}`}
                        onClick={() => play(track.index)}
                      >
                        <span className="no">{String(track.index + 1).padStart(2, "0")}</span>
                        <span className="name">{track.title}</span>
                        {current ? <span className="now">Now playing</span> : null}
                        <span className="len">{formatDuration(track.durationMs)}</span>
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>

          <details className="details">
            <summary>Details</summary>
            <dl className="facts">
              <dt>On this computer</dt>
              <dd>
                {held} of {tracks.length} {tracks.length === 1 ? "track" : "tracks"}
              </dd>
              <dt>Size</dt>
              <dd>{formatBytes(sizeBytes)}</dd>
              <dt>Released</dt>
              <dd>{formatDate(summary.releaseAt)}</dd>
              {credits.length > 0 ? (
                <>
                  <dt>Credits</dt>
                  <dd>{credits.map((credit) => `${credit.name}: ${credit.role}`).join("; ")}</dd>
                </>
              ) : null}
            </dl>
          </details>
        </div>

        <aside>
          {linerNotes ? (
            <div className="liner prose">
              <span className="label">From the artist</span>
              {linerNotes}
            </div>
          ) : null}
          <SupportLinks links={supportLinks} name={summary.artistName} />
          {moreFromArtist.length > 0 ? (
            <section aria-labelledby="more">
              <h2 id="more">More from {summary.artistName}</h2>
              <Crate releases={moreFromArtist} label={`More from ${summary.artistName}`} />
            </section>
          ) : null}
        </aside>
      </div>
    </article>
  );
}
