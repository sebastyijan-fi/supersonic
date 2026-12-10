import {
  describeError,
  isNodeError,
  problemsFor,
  useArtistPage,
  useIdentity,
  useSetArtistPage,
  type ArtistPage,
  type Gig,
  type LinkKind,
  type Problem,
  type SupportLink,
} from "@supersonic/client-core";
import { useState, type FormEvent } from "react";

import { Loading, Notice, Problems } from "../components/ui";
import { href } from "../router";

const KINDS: { kind: LinkKind; label: string }[] = [
  { kind: "support", label: "Support (shop, tips, merch)" },
  { kind: "social", label: "Elsewhere (website, newsletter, accounts)" },
  { kind: "other", label: "Other" },
];

/** What the artist says of themselves: a text, links, gigs. All of it
 * optional; what is empty is not shown to anybody. */
export function YourPage() {
  const identity = useIdentity();
  const page = useArtistPage();
  const save = useSetArtistPage();
  if (!identity.data) return <Loading error={identity.error} />;
  if (!identity.data.exists) {
    return (
      <div>
        <h1>Your page</h1>
        <p>
          This is for artists. <a href={href({ name: "identity" })}>Release your own music</a>{" "}
          first.
        </p>
      </div>
    );
  }
  if (!page.data) return <Loading error={page.error} />;
  return (
    <div>
      <h1>Your page</h1>
      <p className="muted">
        What listeners see on your artist page, beside your music. Everything here is optional:
        what you leave empty is not shown.
      </p>
      {/* The form starts again from what was saved. */}
      <Form key={written(page.data)} saved={page.data} save={save} />
    </div>
  );
}

/** A page as one text, to tell two apart whatever order their fields
 * came in. */
function written(page: ArtistPage): string {
  return JSON.stringify([
    page.about,
    page.links.map((link) => [link.label, link.url, link.kind]),
    page.gigs.map((gig) => [gig.date, gig.venue, gig.city, gig.url]),
  ]);
}

function Form(props: { saved: ArtistPage; save: ReturnType<typeof useSetArtistPage> }) {
  const { saved, save } = props;
  const [about, setAbout] = useState(saved.about);
  const [links, setLinks] = useState<SupportLink[]>(saved.links);
  const [gigs, setGigs] = useState<Gig[]>(saved.gigs);
  const changed = written({ about, links, gigs }) !== written(saved);
  const problems: Problem[] =
    save.error && isNodeError(save.error) && save.error.kind === "invalid" ? save.error.problems : [];
  const submit = (event: FormEvent) => {
    event.preventDefault();
    save.mutate({ about, links, gigs });
  };
  const link = (index: number, change: Partial<SupportLink>) =>
    setLinks(links.map((other, at) => (at === index ? { ...other, ...change } : other)));
  const gig = (index: number, change: Partial<Gig>) =>
    setGigs(gigs.map((other, at) => (at === index ? { ...other, ...change } : other)));

  return (
    <form onSubmit={submit} className="stack-form page-form">
      <label htmlFor="about">About you</label>
      <textarea
        id="about"
        rows={6}
        value={about}
        maxLength={4000}
        onChange={(event) => setAbout(event.target.value)}
      />
      <Problems problems={problemsFor(problems, "about")} />

      <fieldset>
        <legend>Links</legend>
        <p className="muted small">
          Where people can support you, and where else you are. Web addresses that begin with
          https://.
        </p>
        {links.map((item, index) => (
          <div key={index}>
            <div className="inline-form">
              <label htmlFor={`link-label-${index}`} className="visually-hidden">
                Name, link {index + 1}
              </label>
              <input
                id={`link-label-${index}`}
                value={item.label}
                placeholder="Name"
                maxLength={60}
                onChange={(event) => link(index, { label: event.target.value })}
              />
              <label htmlFor={`link-url-${index}`} className="visually-hidden">
                Address, link {index + 1}
              </label>
              <input
                id={`link-url-${index}`}
                className="wide"
                value={item.url}
                placeholder="https://…"
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => link(index, { url: event.target.value })}
              />
              <label htmlFor={`link-kind-${index}`} className="visually-hidden">
                Kind, link {index + 1}
              </label>
              <select
                id={`link-kind-${index}`}
                value={item.kind}
                onChange={(event) => link(index, { kind: event.target.value as LinkKind })}
              >
                {KINDS.map((kind) => (
                  <option key={kind.kind} value={kind.kind}>
                    {kind.label}
                  </option>
                ))}
              </select>
              <button
                type="button"
                aria-label={`Remove link ${index + 1}`}
                onClick={() => setLinks(links.filter((_, at) => at !== index))}
              >
                Remove
              </button>
            </div>
            <Problems
              problems={[
                ...problemsFor(problems, `links.${index}.label`),
                ...problemsFor(problems, `links.${index}.url`),
              ]}
            />
          </div>
        ))}
        <button
          type="button"
          disabled={links.length >= 16}
          onClick={() => setLinks([...links, { label: "", url: "", kind: "support" }])}
        >
          Add a link
        </button>
        <Problems problems={problemsFor(problems, "links")} />
      </fieldset>

      <fieldset>
        <legend>Gigs</legend>
        <p className="muted small">
          Leave this empty if you do not play live. A gig stops being shown the day after; remove
          it here when you like.
        </p>
        {gigs.map((item, index) => (
          <div key={index}>
            <div className="inline-form">
              <label htmlFor={`gig-date-${index}`} className="visually-hidden">
                Day, gig {index + 1}
              </label>
              <input
                id={`gig-date-${index}`}
                type="date"
                value={item.date}
                onChange={(event) => gig(index, { date: event.target.value })}
              />
              <label htmlFor={`gig-venue-${index}`} className="visually-hidden">
                Venue, gig {index + 1}
              </label>
              <input
                id={`gig-venue-${index}`}
                value={item.venue}
                placeholder="Venue"
                maxLength={90}
                onChange={(event) => gig(index, { venue: event.target.value })}
              />
              <label htmlFor={`gig-city-${index}`} className="visually-hidden">
                City, gig {index + 1}
              </label>
              <input
                id={`gig-city-${index}`}
                value={item.city}
                placeholder="City"
                maxLength={60}
                onChange={(event) => gig(index, { city: event.target.value })}
              />
              <label htmlFor={`gig-url-${index}`} className="visually-hidden">
                Tickets, gig {index + 1}
              </label>
              <input
                id={`gig-url-${index}`}
                className="wide"
                value={item.url}
                placeholder="Tickets: https://… (optional)"
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => gig(index, { url: event.target.value })}
              />
              <button
                type="button"
                aria-label={`Remove gig ${index + 1}`}
                onClick={() => setGigs(gigs.filter((_, at) => at !== index))}
              >
                Remove
              </button>
            </div>
            <Problems
              problems={["date", "venue", "city", "url"].flatMap((field) =>
                problemsFor(problems, `gigs.${index}.${field}`),
              )}
            />
          </div>
        ))}
        <button
          type="button"
          disabled={gigs.length >= 24}
          onClick={() => setGigs([...gigs, { date: "", venue: "", city: "", url: "" }])}
        >
          Add a gig
        </button>
        <Problems problems={problemsFor(problems, "gigs")} />
      </fieldset>

      {save.error && problems.length === 0 ? (
        <Notice kind="error">{describeError(save.error)}</Notice>
      ) : null}
      <p className="muted small">
        Public: saving signs this with your artist key and sends it to your server, where anyone
        who finds your music can read it. If your server is away, it gets it when it is back.
      </p>
      <div>
        <button type="submit" className="primary" disabled={!changed || save.isPending}>
          {save.isPending ? "Saving…" : "Save"}
        </button>
        {save.isSuccess && !changed ? <span role="status"> Saved.</span> : null}
      </div>
    </form>
  );
}
