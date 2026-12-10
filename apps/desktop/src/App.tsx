import {
  formatBytes,
  NodeProvider,
  useIdentity,
  useSharingLimits,
  useSharingUsage,
  type NodeClient,
} from "@supersonic/client-core";
import type { QueryClient } from "@tanstack/react-query";

import { PlayerBar } from "./components/PlayerBar";
import { Bar, Loading } from "./components/ui";
import { FilesProvider, type Files } from "./platform";
import { href, replace, useRoute, type Route } from "./router";
import { Artist, Artists } from "./screens/Artists";
import { Identity } from "./screens/Identity";
import { BackedUp, Library, OutSoon } from "./screens/Library";
import { MusicServer } from "./screens/MusicServer";
import { Publish } from "./screens/Publish";
import { Release } from "./screens/Release";
import { Server } from "./screens/Server";
import { FrontPage } from "./screens/FrontPage";
import { Operate } from "./screens/Operate";
import { YourPage } from "./screens/YourPage";
import { Search } from "./screens/Search";
import { Sharing } from "./screens/Sharing";

type Item = { route: Route; label: string };
const LISTEN: Item[] = [
  { route: { name: "front" }, label: "Front page" },
  { route: { name: "library" }, label: "Library" },
  { route: { name: "artists" }, label: "Artists" },
  { route: { name: "backed-up" }, label: "Backed up" },
  { route: { name: "out-soon" }, label: "Out soon" },
];
const STUDIO: Item[] = [
  { route: { name: "publish" }, label: "Publish a release" },
  { route: { name: "page" }, label: "Your page" },
  { route: { name: "server" }, label: "Your server" },
  { route: { name: "identity" }, label: "Backup words" },
];
const HOST: Item[] = [{ route: { name: "operate" }, label: "Run a server" }];
const PAUSED = {
  quietHours: "Sharing paused · quiet hours",
  notOnWifi: "Sharing paused · not on Wi-Fi",
  uploadCapReached: "Sharing paused · this month's limit reached",
};

function Screen(props: { route: Route }) {
  switch (props.route.name) {
    case "front":
      return <FrontPage />;
    case "operate":
      return <Operate />;
    case "page":
      return <YourPage />;
    case "library":
      return <Library />;
    case "artists":
      return <Artists />;
    case "artist":
      return <Artist id={props.route.id} />;
    case "backed-up":
      return <BackedUp />;
    case "out-soon":
      return <OutSoon />;
    case "release":
      return <Release id={props.route.id} />;
    case "publish":
      return <Publish />;
    case "server":
      return <Server />;
    case "music-server":
      return <MusicServer link={props.route.link} />;
    case "search":
      return <Search query={props.route.query} />;
    case "sharing":
      return <Sharing />;
    case "identity":
      return <Identity />;
  }
}

/** The search box: results follow what is typed. */
function SearchBox(props: { current: Route }) {
  const query = props.current.name === "search" ? props.current.query : "";
  return (
    <form role="search" onSubmit={(event) => event.preventDefault()}>
      <input
        type="search"
        aria-label="Search"
        placeholder="Search"
        value={query}
        onChange={(event) => replace({ name: "search", query: event.target.value })}
        autoComplete="off"
        spellCheck={false}
      />
    </form>
  );
}

function Links(props: { items: Item[]; current: Route }) {
  // A release, an artist's page or a music server belongs to no menu
  // entry.
  return props.items.map(({ route, label }) => (
    <a
      key={route.name}
      href={href(route)}
      aria-current={props.current.name === route.name ? "page" : undefined}
    >
      {label}
    </a>
  ));
}

/** What this computer gives, in one small box: the mesh, kept quiet. */
function SharingBox() {
  const usage = useSharingUsage();
  const limits = useSharingLimits();
  if (!usage.data || !limits.data) return null;
  return (
    <aside className="sharing-box" aria-label="Sharing">
      <div className="label">You’re sharing</div>
      <Bar
        value={usage.data.uploadedBytesThisMonth}
        max={limits.data.monthlyUploadCapBytes}
        label="Shared this month"
      />
      <p>
        {formatBytes(usage.data.uploadedBytesThisMonth)} of{" "}
        {formatBytes(limits.data.monthlyUploadCapBytes)} this month
        {limits.data.wifiOnly ? " · Wi-Fi only" : ""}
      </p>
      <a href={href({ name: "sharing" })}>Sharing settings</a>
    </aside>
  );
}

function StatusLine() {
  const usage = useSharingUsage();
  if (!usage.data) return null;
  const paused = usage.data.paused;
  return (
    <div className="topbar">
      <span className="status-line" role="status" data-paused={paused !== null}>
        {paused ? PAUSED[paused] : "Online · sharing with listeners nearby"}
      </span>
    </div>
  );
}

function Shell() {
  const route = useRoute();
  const identity = useIdentity();
  if (!identity.data) return <Loading error={identity.error} />;

  // An identity whose backup words are not written down yet: nothing
  // else until they are. This is the step that cannot be skipped.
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
        <div className="brand">SUPERSONIC</div>
        <SearchBox current={route} />
        <div className="label">Listen</div>
        <div className="listen">
          <Links items={LISTEN} current={route} />
        </div>
        <hr />
        <div className="label">Studio</div>
        {identity.data.exists ? (
          <Links items={STUDIO} current={route} />
        ) : (
          // Being an artist is something you choose, not something the
          // app asks of everyone.
          <a href={href({ name: "identity" })}>Release your own music</a>
        )}
        <hr />
        <div className="label">Host</div>
        <Links items={HOST} current={route} />
        <SharingBox />
      </nav>
      <main className="content">
        <StatusLine />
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
