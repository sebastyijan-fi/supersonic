import { NodeProvider, useIdentity, type NodeClient } from "@supersonic/client-core";
import type { QueryClient } from "@tanstack/react-query";

import { PlayerBar } from "./components/PlayerBar";
import { Loading } from "./components/ui";
import { FilesProvider, type Files } from "./platform";
import { href, useRoute, type Route } from "./router";
import { Identity } from "./screens/Identity";
import { Library } from "./screens/Library";
import { Publish } from "./screens/Publish";
import { Release } from "./screens/Release";
import { Server } from "./screens/Server";
import { Sharing } from "./screens/Sharing";

const NAV: { route: Route; label: string }[] = [
  { route: { name: "library" }, label: "Library" },
  { route: { name: "publish" }, label: "Publish" },
  { route: { name: "server" }, label: "Your server" },
  { route: { name: "sharing" }, label: "Sharing" },
  { route: { name: "identity" }, label: "Artist identity" },
];

function Screen(props: { route: Route }) {
  switch (props.route.name) {
    case "library":
      return <Library />;
    case "release":
      return <Release id={props.route.id} />;
    case "publish":
      return <Publish />;
    case "server":
      return <Server />;
    case "sharing":
      return <Sharing />;
    case "identity":
      return <Identity />;
  }
}

function Shell() {
  const route = useRoute();
  const identity = useIdentity();
  if (!identity.data) return <Loading error={identity.error} />;

  // An identity whose recovery key is not backed up yet: nothing else
  // until it is. This is the step that cannot be skipped.
  if (identity.data.exists && !identity.data.backupConfirmed) {
    return (
      <div className="gate">
        <main className="content">
          <Identity />
        </main>
      </div>
    );
  }

  return (
    <div className="shell">
      <nav className="nav" aria-label="Main">
        <div className="brand">Supersonic</div>
        {NAV.map(({ route: to, label }) => (
          <a key={to.name} href={href(to)} aria-current={route.name === to.name ? "page" : undefined}>
            {label}
          </a>
        ))}
      </nav>
      <main className="content">
        <Screen route={route} />
      </main>
      <PlayerBar />
    </div>
  );
}

export function App(props: { client: NodeClient; files: Files; queryClient?: QueryClient }) {
  return (
    <NodeProvider client={props.client} queryClient={props.queryClient}>
      <FilesProvider value={props.files}>
        <Shell />
      </FilesProvider>
    </NodeProvider>
  );
}
