import {
  describeError,
  formatBytes,
  useArtist,
  useFollowArtist,
  useLibrary,
  usePinArtist,
  useRemoveFromDevice,
} from "@supersonic/client-core";

import { Crate, Gigs, Loading, Notice, SupportLinks } from "../components/ui";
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
              {artist.pinned ? " · backed up" : artist.followed ? " · following" : ""}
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
  const remove = useRemoveFromDevice();
  const follow = useFollowArtist();
  if (!artist.data) return <Loading error={artist.error} />;
  const { summary, bio, supportLinks, gigs, releases } = artist.data;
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
      {bio ? <p className="lede prose">{bio}</p> : null}
      <div className="actions">
        {summary.pinned ? null : (
          <button
            type="button"
            aria-pressed={summary.followed}
            disabled={follow.isPending}
            onClick={() => follow.mutate({ artistId: summary.id, followed: !summary.followed })}
          >
            {summary.followed ? "✓ Following" : "Follow"}
          </button>
        )}
        <button
          type="button"
          aria-pressed={summary.pinned}
          onClick={() => pin.mutate({ artistId: summary.id, pinned: !summary.pinned })}
        >
          {summary.pinned ? "✓ Backing up this artist" : "Back up this artist"}
        </button>
        {summary.heldBytes > 0 ? (
          <button
            type="button"
            disabled={remove.isPending}
            onClick={() => remove.mutate({ artistId: summary.id })}
          >
            Remove from this computer ({formatBytes(summary.heldBytes)})
          </button>
        ) : null}
      </div>
      {summary.pinned ? null : summary.heldBytes > 0 ? (
        <p className="muted small">
          Not backed up: this music stays until the space is needed for something else.
        </p>
      ) : null}
      {remove.error ? <Notice kind="error">{describeError(remove.error)}</Notice> : null}
      <Gigs gigs={gigs} name={summary.name} />
      <SupportLinks links={supportLinks} name={summary.name} />
      <section aria-labelledby="releases">
        <h2 id="releases">Releases</h2>
        <Crate releases={releases} label={`Releases by ${summary.name}`} />
      </section>
    </article>
  );
}
