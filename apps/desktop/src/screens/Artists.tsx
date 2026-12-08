import { useArtist, useLibrary, usePinArtist } from "@supersonic/client-core";

import { Crate, Loading, SupportLinks } from "../components/ui";
import { href } from "../router";

export function Artists() {
  const library = useLibrary();
  if (!library.data) return <Loading error={library.error} />;
  return (
    <div>
      <h1>Artists</h1>
      <ul className="crate" aria-label="Artists">
        {library.data.artists.map((artist) => (
          <li key={artist.id} className="artist-card">
            <a href={href({ name: "artist", id: artist.id })}>
              <strong>{artist.name}</strong>
            </a>
            <span className="muted small">
              {artist.releaseCount} {artist.releaseCount === 1 ? "release" : "releases"}
              {artist.pinned ? " · backed up" : ""}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** An artist's own page: theirs, more than a row in a catalogue. */
export function Artist(props: { id: string }) {
  const artist = useArtist(props.id);
  const pin = usePinArtist();
  if (!artist.data) return <Loading error={artist.error} />;
  const { summary, bio, supportLinks, releases } = artist.data;
  return (
    <article>
      <div className="tags">
        <span className="tag">Artist</span>
        <span className="tag">
          {summary.releaseCount} {summary.releaseCount === 1 ? "release" : "releases"}
        </span>
        {summary.pinned ? <span className="tag solid">Backed up</span> : null}
      </div>
      <h1>{summary.name}</h1>
      {bio ? <p className="lede">{bio}</p> : null}
      <div className="actions">
        <button
          type="button"
          aria-pressed={summary.pinned}
          onClick={() => pin.mutate({ artistId: summary.id, pinned: !summary.pinned })}
        >
          {summary.pinned ? "✓ Backing up this artist" : "Back up this artist"}
        </button>
      </div>
      <SupportLinks links={supportLinks} name={summary.name} />
      <section aria-labelledby="releases">
        <h2 id="releases">Releases</h2>
        <Crate releases={releases} label={`Releases by ${summary.name}`} />
      </section>
    </article>
  );
}
