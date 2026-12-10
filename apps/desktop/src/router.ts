// Which screen is showing: kept in the address's fragment, so that back,
// forward and reload work.
import { useSyncExternalStore } from "react";

export type Route =
  | { name: "front" }
  | { name: "library" }
  | { name: "artists" }
  | { name: "artist"; id: string }
  | { name: "backed-up" }
  | { name: "out-soon" }
  | { name: "release"; id: string }
  | { name: "publish" }
  | { name: "server" }
  // A server this app runs as its operator.
  | { name: "operate" }
  // What the artist says of themselves.
  | { name: "page" }
  // Somebody's server that lists music, by its link. "server" above is
  // the artist's own.
  | { name: "music-server"; link: string }
  | { name: "search"; query: string }
  | { name: "sharing" }
  | { name: "identity" };

export function href(route: Route): string {
  if (route.name === "search") return `#/${route.name}/${encodeURIComponent(route.query)}`;
  if (route.name === "music-server") return `#/${route.name}/${encodeURIComponent(route.link)}`;
  return route.name === "release" || route.name === "artist"
    ? `#/${route.name}/${encodeURIComponent(route.id)}`
    : `#/${route.name}`;
}

export function parse(hash: string): Route {
  const [name, param] = hash.replace(/^#\/?/, "").split("/");
  switch (name) {
    case "release":
    case "artist":
      return param ? { name, id: decodeURIComponent(param) } : { name: "library" };
    case "music-server":
      return param ? { name, link: decodeURIComponent(param) } : { name: "library" };
    case "search":
      return { name, query: param ? decodeURIComponent(param) : "" };
    case "library":
    case "artists":
    case "backed-up":
    case "out-soon":
    case "publish":
    case "server":
    case "operate":
    case "page":
    case "sharing":
    case "identity":
      return { name };
    default:
      return { name: "front" };
  }
}

function subscribe(changed: () => void) {
  window.addEventListener("hashchange", changed);
  return () => window.removeEventListener("hashchange", changed);
}

export function useRoute(): Route {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash);
  return parse(hash);
}

export function go(route: Route) {
  window.location.hash = href(route);
}

/** Goes there without a new step in the history: for what changes at
 * every keystroke. */
export function replace(route: Route) {
  window.history.replaceState(null, "", href(route));
  window.dispatchEvent(new HashChangeEvent("hashchange"));
}
