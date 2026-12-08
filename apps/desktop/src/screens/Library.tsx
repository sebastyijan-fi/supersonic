import {
  formatBytes,
  useLibrary,
  useNode,
  usePinArtist,
  type ReleaseSummary,
} from "@supersonic/client-core";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef } from "react";

import { Artwork, Loading } from "../components/ui";
import { href } from "../router";

const KIND = { single: "Single", ep: "EP", album: "Album" } as const;
const HELD = { none: "Not on this device", partial: "Partly on this device", complete: "On this device" };
const ROW = 64;

function ReleaseRow(props: { release: ReleaseSummary }) {
  const node = useNode();
  const { release } = props;
  return (
    <div className="row">
      <Artwork src={release.artwork} size={48} title={release.title} />
      <div className="row-main">
        <a href={href({ name: "release", id: release.id })}>{release.title}</a>
        <div className="muted">
          {release.artistName} · {KIND[release.kind]} · {release.trackCount}{" "}
          {release.trackCount === 1 ? "track" : "tracks"}
          {release.state === "scheduled" ? " · Scheduled" : ""}
        </div>
      </div>
      <span className="muted">{HELD[release.held]}</span>
      <button
        type="button"
        aria-label={`Play ${release.title}`}
        disabled={release.held === "none"}
        onClick={() => void node.play(release.id, 0)}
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

export function Library() {
  const library = useLibrary();
  const pin = usePinArtist();
  if (!library.data) return <Loading error={library.error} />;
  const { ownReleases, pinnedArtists, heldReleases } = library.data;

  return (
    <div className="library">
      <h1>Library</h1>

      {ownReleases.length > 0 ? (
        <section aria-labelledby="own">
          <h2 id="own">Your releases</h2>
          {ownReleases.map((release) => (
            <ReleaseRow key={release.id} release={release} />
          ))}
        </section>
      ) : null}

      <section aria-labelledby="pinned">
        <h2 id="pinned">Artists you back up</h2>
        {pinnedArtists.length === 0 ? (
          <p className="muted">
            Nobody yet. Open a release and choose “Back up this artist” to keep their music safe
            and help serve it.
          </p>
        ) : (
          pinnedArtists.map((artist) => (
            <div className="row" key={artist.id}>
              <div className="row-main">
                <strong>{artist.name}</strong>
                <div className="muted">
                  {artist.releaseCount} {artist.releaseCount === 1 ? "release" : "releases"} ·{" "}
                  {formatBytes(artist.heldBytes)} on this device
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
      </section>

      <section aria-labelledby="held" className="library-held">
        <h2 id="held">Music on this device</h2>
        {heldReleases.length === 0 ? (
          <p className="muted">Nothing yet.</p>
        ) : (
          <ReleaseList releases={heldReleases} label="Music on this device" />
        )}
      </section>
    </div>
  );
}
