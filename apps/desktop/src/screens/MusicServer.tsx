import { describeLinkError, useFollowServer, useServer } from "@supersonic/client-core";
import { useState } from "react";

import { Crate, Notice } from "../components/ui";

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** Somebody's server and the music it lists. Not the artist's own
 * server: that is `Server`. */
export function MusicServer(props: { link: string }) {
  const server = useServer(props.link);
  const follow = useFollowServer();
  const [copied, setCopied] = useState<boolean | null>(null);
  if (!server.data) {
    return server.error ? (
      <Notice kind="error">{describeLinkError(server.error)}</Notice>
    ) : (
      <p className="muted">Loading…</p>
    );
  }
  const details = server.data;
  const { summary, releases } = details;

  const copy = () => {
    navigator.clipboard.writeText(summary.link).then(
      () => setCopied(true),
      () => setCopied(false),
    );
  };

  return (
    <article>
      <div className="tags">
        <span className="tag">Server</span>
        <span className="tag">{count(summary.artistCount, "artist", "artists")}</span>
        <span className="tag">{count(summary.releaseCount, "release", "releases")}</span>
        {summary.added ? <span className="tag solid">Added</span> : null}
      </div>
      <h1>{summary.name}</h1>
      <p className="label">{details.address}</p>
      {details.description ? <p className="lede">{details.description}</p> : null}
      <p>
        This server lists music. Every release is checked against its artist’s signature before
        it is shown.
      </p>
      <div className="actions">
        <button
          type="button"
          className={summary.added ? undefined : "primary"}
          disabled={follow.isPending}
          onClick={() =>
            follow.mutate({ id: summary.id, link: summary.link, added: !summary.added })
          }
        >
          {summary.added ? "Remove server" : "Add this server"}
        </button>
        <button type="button" onClick={copy}>
          Copy link
        </button>
        {copied ? <span role="status">Copied.</span> : null}
      </div>
      <p className="muted small">
        {summary.added
          ? "What it lists shows in your library. Removing it takes nothing off this computer."
          : "Add it and what it lists shows in your library. Until then nothing is kept."}
      </p>
      {copied === false ? (
        <Notice kind="error">The link could not be copied. Select it below and copy it.</Notice>
      ) : null}
      {follow.error ? <Notice kind="error">{describeLinkError(follow.error)}</Notice> : null}
      <dl className="facts">
        <dt>Link</dt>
        <dd className="link-text">{summary.link}</dd>
        <dt>Notices</dt>
        <dd className="link-text">
          {details.contact
            ? details.contact.replace(/^mailto:/, "")
            : "This server gives no contact for notices."}
        </dd>
        <dt>Last answered</dt>
        <dd>
          {summary.lastAnswered === null
            ? "Never"
            : new Date(summary.lastAnswered * 1000).toLocaleString()}
        </dd>
      </dl>
      <section aria-labelledby="listed">
        <h2 id="listed">Releases</h2>
        {releases.length === 0 ? (
          <p className="muted">This server lists nothing yet.</p>
        ) : (
          <Crate releases={releases} label={`Releases on ${summary.name}`} showArtist />
        )}
      </section>
    </article>
  );
}
