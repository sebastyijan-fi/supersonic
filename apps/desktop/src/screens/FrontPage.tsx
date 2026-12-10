import { useFrontPage, useLibrary } from "@supersonic/client-core";

import { Crate, Loading } from "../components/ui";
import { href } from "../router";

/** The first screen: what is new from what you follow. */
export function FrontPage() {
  const front = useFrontPage();
  const library = useLibrary();
  if (!front.data || !library.data) return <Loading error={front.error ?? library.error} />;
  const { fromArtists, fromServers, outSoon } = front.data;
  const { servers, recentReleases } = library.data;
  const empty = fromArtists.length + fromServers.length + outSoon.length === 0;

  return (
    <div>
      <h1>Front page</h1>
      {empty ? (
        <section aria-label="Getting started">
          <p className="lede">Nothing here yet.</p>
          <p>
            {servers.length === 0
              ? "Music lives on servers that artists and labels run. Paste a link to one, or to a release, in the Library, and what it lists shows here."
              : "Your servers list nothing new. Follow an artist and their releases show here as they come out."}
          </p>
          <p>
            <a href={href({ name: "library" })}>Open the Library</a>
          </p>
        </section>
      ) : null}
      {fromArtists.length > 0 ? (
        <section aria-labelledby="from-artists">
          <h2 id="from-artists">New from artists you follow</h2>
          <Crate releases={fromArtists} label="New from artists you follow" showArtist />
        </section>
      ) : null}
      {outSoon.length > 0 ? (
        <section aria-labelledby="front-soon">
          <h2 id="front-soon">Out soon</h2>
          <Crate releases={outSoon} label="Out soon" showArtist />
        </section>
      ) : null}
      {fromServers.length > 0 ? (
        <section aria-labelledby="from-servers">
          <h2 id="from-servers">New on your servers</h2>
          <Crate releases={fromServers} label="New on your servers" showArtist />
        </section>
      ) : null}
      {recentReleases.length > 0 ? (
        <section aria-labelledby="front-recent">
          <h2 id="front-recent">Pick up where you left off</h2>
          <Crate releases={recentReleases.slice(0, 6)} label="Recently played" showArtist />
        </section>
      ) : null}
    </div>
  );
}
