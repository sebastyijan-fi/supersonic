import {
  describeLinkError,
  formatBytes,
  formatDate,
  useLibrary,
  useOpenLink,
  usePinArtist,
  usePlayer,
  type ReleaseSummary,
} from "@supersonic/client-core";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef, useState, type FormEvent } from "react";

import { Artwork, Crate, kindName, Loading, Notice } from "../components/ui";
import { go, href } from "../router";

const HELD = { none: "Not here yet", partial: "Partly here", complete: "" };
const ROW = 76;

function ReleaseRow(props: { release: ReleaseSummary }) {
  const player = usePlayer();
  const { release } = props;
  return (
    <div className="row">
      <Artwork src={release.artwork} size={56} title={release.title} />
      <div className="row-main">
        <a href={href({ name: "release", id: release.id })}>{release.title}</a>
        <div className="muted small">
          {release.artistName} · {kindName(release.kind)} · {release.trackCount}{" "}
          {release.trackCount === 1 ? "track" : "tracks"}
        </div>
      </div>
      <span className="label">{HELD[release.held]}</span>
      <button
        type="button"
        aria-label={`Play ${release.title}`}
        disabled={release.held === "none"}
        onClick={() => void player.play(release.id, 0).catch(() => {})}
      >
        ▶ Play
      </button>
    </div>
  );
}

/** A list that only builds the rows in view: a library can be long. */
function ReleaseList(props: { releases: ReleaseSummary[]; label: string }) {
  const scroller = useRef<HTMLDivElement>(null);
  // The virtualizer is one object that changes inside, so React Compiler
  // leaves this component alone. That is what is wanted here.
  // eslint-disable-next-line react-hooks/incompatible-library
  const rows = useVirtualizer({
    count: props.releases.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    overscan: 8,
  });
  return (
    <div ref={scroller} className="list" role="list" aria-label={props.label}>
      <div style={{ height: rows.getTotalSize(), position: "relative" }}>
        {rows.getVirtualItems().map((item) => (
          <div
            key={item.key}
            role="listitem"
            style={{ position: "absolute", top: item.start, height: ROW, left: 0, right: 0 }}
          >
            <ReleaseRow release={props.releases[item.index]!} />
          </div>
        ))}
      </div>
    </div>
  );
}

/** Where a link somebody was given goes in: to a release, or to a
 * server and what it lists. */
function OpenLink() {
  const open = useOpenLink();
  const [link, setLink] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (link.trim() === "") return;
    open.mutate(link, {
      onSuccess: (opened) => {
        setLink("");
        go(
          opened.type === "release"
            ? { name: "release", id: opened.data }
            : { name: "music-server", link: opened.data.summary.link },
        );
      },
    });
  };

  return (
    <section aria-label="Open a link">
      <form onSubmit={submit} className="inline-form">
        <label htmlFor="link">Paste a link</label>
        <input
          id="link"
          className="wide"
          value={link}
          onChange={(event) => setLink(event.target.value)}
          placeholder="https://…"
          autoComplete="off"
          spellCheck={false}
        />
        <button type="submit" className="primary" disabled={open.isPending}>
          Open
        </button>
      </form>
      <p className="muted small">A link to a release, or to a server that lists music.</p>
      {open.error ? <Notice kind="error">{describeLinkError(open.error)}</Notice> : null}
    </section>
  );
}

export function Library() {
  const library = useLibrary();
  if (!library.data) return <Loading error={library.error} />;
  const own = library.data.ownReleases.filter((release) => release.state !== "scheduled");
  const here = library.data.heldReleases.filter((release) => release.state !== "scheduled");
  const { servers, listedReleases, keptReleases, recentReleases } = library.data;

  return (
    <div className="library">
      <h1>Library</h1>
      <OpenLink />
      {own.length > 0 ? (
        <section aria-labelledby="own">
          <h2 id="own">Your releases</h2>
          <Crate releases={own} label="Your releases" />
        </section>
      ) : null}
      {keptReleases.length > 0 ? (
        <section aria-labelledby="kept">
          <h2 id="kept">Kept</h2>
          <Crate releases={keptReleases} label="Kept" showArtist />
        </section>
      ) : null}
      {recentReleases.length > 0 ? (
        <section aria-labelledby="recent">
          <h2 id="recent">Recently played</h2>
          <p className="muted small">
            Here for now. Keep a release to hold on to it; the rest makes room when space is
            needed.
          </p>
          <Crate releases={recentReleases} label="Recently played" showArtist />
        </section>
      ) : null}
      <section aria-labelledby="servers">
        <h2 id="servers">Servers</h2>
        {servers.length === 0 ? (
          <p className="muted">
            No servers yet. Paste a server’s link above and choose “Add this server”: what it
            lists will show here.
          </p>
        ) : (
          <ul className="crate" aria-label="Servers">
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
        )}
      </section>
      {servers.length > 0 ? (
        <section aria-labelledby="listed">
          <h2 id="listed">From your servers</h2>
          {listedReleases.length === 0 ? (
            <p className="muted">Your servers list nothing yet.</p>
          ) : (
            <Crate releases={listedReleases} label="From your servers" showArtist />
          )}
        </section>
      ) : null}
      <section aria-labelledby="held" className="library-held">
        <h2 id="held">On this computer</h2>
        {here.length === 0 ? (
          <p className="muted">Nothing yet. Open a link to a release, or find an artist.</p>
        ) : (
          <ReleaseList releases={here} label="On this computer" />
        )}
      </section>
    </div>
  );
}

export function BackedUp() {
  const library = useLibrary();
  const pin = usePinArtist();
  if (!library.data) return <Loading error={library.error} />;
  const artists = library.data.pinnedArtists;
  return (
    <div>
      <h1>Backed up</h1>
      <p>
        You keep everything these artists release on this computer and pass it on to other
        listeners. It keeps their music playable for everyone, even when their own server is
        offline.
      </p>
      {artists.length === 0 ? (
        <p className="muted">Nobody yet. Open a release and choose “Back up this artist”.</p>
      ) : (
        artists.map((artist) => (
          <div className="row" key={artist.id}>
            <div className="row-main">
              <a href={href({ name: "artist", id: artist.id })}>{artist.name}</a>
              <div className="muted small">
                {artist.releaseCount} {artist.releaseCount === 1 ? "release" : "releases"} ·{" "}
                {formatBytes(artist.heldBytes)} on this computer
              </div>
            </div>
            <button
              type="button"
              aria-label={`Stop backing up ${artist.name}`}
              onClick={() => pin.mutate({ artistId: artist.id, pinned: false })}
            >
              Stop backing up
            </button>
          </div>
        ))
      )}
    </div>
  );
}

export function OutSoon() {
  const library = useLibrary();
  if (!library.data) return <Loading error={library.error} />;
  const soon = [...library.data.ownReleases, ...library.data.heldReleases]
    .filter((release) => release.state === "scheduled")
    .sort((a, b) => a.releaseAt - b.releaseAt);
  return (
    <div>
      <h1>Out soon</h1>
      {soon.length === 0 ? (
        <p className="muted">
          Nothing announced. Releases from artists you back up show here before they come out.
        </p>
      ) : (
        soon.map((release) => (
          <div className="row" key={release.id}>
            <Artwork src={release.artwork} size={56} title={release.title} />
            <div className="row-main">
              <a href={href({ name: "release", id: release.id })}>{release.title}</a>
              <div className="muted small">
                {release.artistName} · {kindName(release.kind)}
              </div>
            </div>
            <span className="tag">Out {formatDate(release.releaseAt)}</span>
          </div>
        ))
      )}
    </div>
  );
}
