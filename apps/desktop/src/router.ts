// Which screen is showing: kept in the address's fragment, so that back,
// forward and reload work.
import { useSyncExternalStore } from "react";

export type Route =
  | { name: "library" }
  | { name: "release"; id: string }
  | { name: "publish" }
  | { name: "server" }
  | { name: "sharing" }
  | { name: "identity" };

export function href(route: Route): string {
  return route.name === "release" ? `#/release/${encodeURIComponent(route.id)}` : `#/${route.name}`;
}

export function parse(hash: string): Route {
  const [name, param] = hash.replace(/^#\/?/, "").split("/");
  switch (name) {
    case "release":
      return param ? { name, id: decodeURIComponent(param) } : { name: "library" };
    case "publish":
    case "server":
    case "sharing":
    case "identity":
      return { name };
    default:
      return { name: "library" };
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
