// Small shared pieces. Anything with behaviour (sliders, switches,
// dialogs, progress) comes from Radix; these only dress them.
import { formatDate, safeUrl } from "@supersonic/client-core";
import type { Problem, ReleaseSummary, SupportLink } from "@supersonic/client-core";
import { Progress } from "radix-ui";
import type { ReactNode } from "react";

import { useFiles } from "../platform";
import { href } from "../router";

export function Artwork(props: { src: string | null; size: number; title: string }) {
  const style = { width: props.size, height: props.size };
  return props.src ? (
    <img className="artwork" src={props.src} alt={`Cover of ${props.title}`} style={style} />
  ) : (
    <div className="artwork artwork-none" aria-hidden="true" style={style} />
  );
}

export function Bar(props: { value: number; max: number; label: string }) {
  const percent = props.max > 0 ? Math.min(100, (100 * props.value) / props.max) : 0;
  return (
    <Progress.Root className="bar" value={percent} max={100} aria-label={props.label}>
      <Progress.Indicator className="bar-fill" style={{ width: `${percent}%` }} />
    </Progress.Root>
  );
}

export function Problems(props: { problems: Problem[] }) {
  if (props.problems.length === 0) return null;
  return (
    <ul className="problems">
      {props.problems.map((problem, index) => (
        <li key={index} className={problem.severity} role={problem.severity === "error" ? "alert" : "note"}>
          {problem.message}
        </li>
      ))}
    </ul>
  );
}

export function Notice(props: { kind: "error" | "warning" | "ok"; children: ReactNode }) {
  return (
    <p className={`notice ${props.kind}`} role={props.kind === "error" ? "alert" : "status"}>
      {props.children}
    </p>
  );
}

export function Loading(props: { error: unknown }) {
  return props.error ? (
    <Notice kind="error">The node did not answer.</Notice>
  ) : (
    <p className="muted">Loading…</p>
  );
}

const KIND = { single: "Single", ep: "EP", album: "Album" } as const;
export const kindName = (kind: keyof typeof KIND) => KIND[kind];

/** Covers side by side, like records in a crate. */
export function Crate(props: { releases: ReleaseSummary[]; label: string; showArtist?: boolean }) {
  return (
    <ul className="crate" aria-label={props.label}>
      {props.releases.map((release) => (
        <li key={release.id}>
          <a href={href({ name: "release", id: release.id })}>
            <Artwork src={release.artwork} size={150} title={release.title} />
            <strong>{release.title}</strong>
          </a>
          <span className="muted small">
            {props.showArtist ? `${release.artistName} · ` : ""}
            {release.state === "scheduled"
              ? `Out ${formatDate(release.releaseAt)}`
              : kindName(release.kind)}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Ways to support an artist. The addresses are the artist's own, so
 * only safe ones are shown, and they open in the browser, not here. */
export function SupportLinks(props: { links: SupportLink[]; name: string }) {
  const files = useFiles();
  const safe = props.links.flatMap((link) => {
    const url = safeUrl(link.url);
    return url ? [{ label: link.label, url }] : [];
  });
  if (safe.length === 0) return null;
  return (
    <section aria-label={`Support ${props.name}`}>
      <h2>Support {props.name}</h2>
      <div className="actions">
        {safe.map((link) => (
          <button key={link.url} type="button" onClick={() => files.openExternal(link.url)}>
            {link.label} ↗
          </button>
        ))}
      </div>
    </section>
  );
}
