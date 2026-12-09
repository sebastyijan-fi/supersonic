import { formatDuration, usePlayer, useSearch } from "@supersonic/client-core";

import { Crate, Loading } from "../components/ui";
import { href } from "../router";

/** What a search found among everything this computer knows. The
 * search runs here: nothing typed leaves the computer. */
export function Search(props: { query: string }) {
  const found = useSearch(props.query);
  const player = usePlayer();
  if (props.query.trim() === "") {
    return (
      <div>
        <h1>Search</h1>
        <p className="muted">
          Type a name or a title. The search covers your library and what your servers list.
        </p>
      </div>
    );
  }
  if (!found.data) return <Loading error={found.error} />;
  const { artists, releases, tracks, servers } = found.data;
  const nothing = artists.length + releases.length + tracks.length + servers.length === 0;
  return (
    <div>
      <h1>Search</h1>
      <p className="label">“{props.query}”</p>
      {nothing ? (
        <p className="muted">
          Nothing found. The search covers your library and what your servers list; add a server
          to find more.
        </p>
      ) : null}
      {artists.length > 0 ? (
        <section aria-labelledby="found-artists">
          <h2 id="found-artists">Artists</h2>
          <ul className="crate" aria-label="Artists found">
            {artists.map((artist) => (
              <li key={artist.id} className="artist-card">
                <a href={href({ name: "artist", id: artist.id })}>
                  <strong>{artist.name}</strong>
                </a>
                <span className="muted small">
                  {artist.releaseCount} {artist.releaseCount === 1 ? "release" : "releases"}
                </span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {releases.length > 0 ? (
        <section aria-labelledby="found-releases">
          <h2 id="found-releases">Releases</h2>
          <Crate releases={releases} label="Releases found" showArtist />
        </section>
      ) : null}
      {tracks.length > 0 ? (
        <section aria-labelledby="found-tracks">
          <h2 id="found-tracks">Tracks</h2>
          <div role="list" aria-label="Tracks found">
            {tracks.map((hit) => (
              <div className="row" role="listitem" key={`${hit.release.id}/${hit.trackIndex}`}>
                <div className="row-main">
                  <strong>{hit.title}</strong>
                  <div className="muted small">
                    {hit.release.artistName} ·{" "}
                    <a href={href({ name: "release", id: hit.release.id })}>{hit.release.title}</a>
                  </div>
                </div>
                <span className="label">{formatDuration(hit.durationMs)}</span>
                <button
                  type="button"
                  aria-label={`Play ${hit.title}`}
                  disabled={hit.release.state === "scheduled"}
                  onClick={() => void player.play(hit.release.id, hit.trackIndex).catch(() => {})}
                >
                  ▶ Play
                </button>
              </div>
            ))}
          </div>
        </section>
      ) : null}
      {servers.length > 0 ? (
        <section aria-labelledby="found-servers">
          <h2 id="found-servers">Servers</h2>
          <ul className="crate" aria-label="Servers found">
            {servers.map((server) => (
              <li key={server.id} className="artist-card">
                <a href={href({ name: "music-server", link: server.link })}>
                  <strong>{server.name}</strong>
                </a>
                <span className="muted small">
                  {server.releaseCount} {server.releaseCount === 1 ? "release" : "releases"}
                </span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}
