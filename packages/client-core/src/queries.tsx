// Asking the node, with a cache: TanStack Query. Events from the node
// update or invalidate the cache, so a screen never polls.
import {
  QueryClient,
  QueryClientProvider,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { useStore } from "zustand";

import type { NodeClient } from "./client";
import { createNodeStore, type NodeState, type NodeStore } from "./store";
import type { ArtistPage, NodeEvent, Quality, ServerProfileInput, SharingLimits } from "./types";

export const keys = {
  library: ["library"] as const,
  release: (id: string) => ["release", id] as const,
  artist: (id: string) => ["artist", id] as const,
  origin: ["origin"] as const,
  limits: ["sharing", "limits"] as const,
  quality: ["quality"] as const,
  operated: ["operated"] as const,
  overview: (serverId: string) => ["operated", serverId] as const,
  usage: ["sharing", "usage"] as const,
  identity: ["identity"] as const,
  page: ["artist-page"] as const,
  /** A music server, by its link. */
  server: (link: string) => ["server", link] as const,
};

/** Puts an event where the screens will see it. */
export function applyEvent(event: NodeEvent, store: NodeStore, queries: QueryClient): void {
  store.getState().apply(event);
  switch (event.type) {
    case "origin":
      queries.setQueryData(keys.origin, event.data);
      break;
    case "sharing":
      queries.setQueryData(keys.usage, event.data);
      break;
    case "libraryChanged":
      void queries.invalidateQueries({ queryKey: keys.library });
      void queries.invalidateQueries({ queryKey: ["release"] });
      void queries.invalidateQueries({ queryKey: ["artist"] });
      void queries.invalidateQueries({ queryKey: keys.origin });
      void queries.invalidateQueries({ queryKey: ["server"] });
      break;
    default:
      break;
  }
}

export function createQueryClient(): QueryClient {
  return new QueryClient({
    defaultOptions: {
      // The node is on this machine and says when things change: nothing
      // goes stale by itself, and a failure is not worth retrying blind.
      queries: { staleTime: Infinity, retry: false, refetchOnWindowFocus: false },
      mutations: { retry: false },
    },
  });
}

interface Connection {
  client: NodeClient;
  store: NodeStore;
}

const NodeContext = createContext<Connection | null>(null);

/** Connects everything below it to a node. */
export function NodeProvider(props: {
  client: NodeClient;
  queryClient?: QueryClient;
  children: ReactNode;
}) {
  const [queries] = useState(() => props.queryClient ?? createQueryClient());
  const [store] = useState(createNodeStore);
  const { client } = props;

  useEffect(() => {
    let stop: (() => void) | undefined;
    let over = false;
    void client
      .subscribe((event) => applyEvent(event, store, queries))
      .then((unsubscribe) => {
        if (over) unsubscribe();
        else stop = unsubscribe;
      });
    // Whatever was playing before this window opened.
    void client.getPlayback().then((playback) => {
      if (!over) store.getState().setPlayback(playback);
    });
    return () => {
      over = true;
      stop?.();
    };
  }, [client, store, queries]);

  return (
    <NodeContext.Provider value={{ client, store }}>
      <QueryClientProvider client={queries}>{props.children}</QueryClientProvider>
    </NodeContext.Provider>
  );
}

function useConnection(): Connection {
  const connection = useContext(NodeContext);
  if (!connection) throw new Error("useNode outside a NodeProvider");
  return connection;
}

export const useNode = (): NodeClient => useConnection().client;

/** A piece of what the node says without being asked. */
export function useNodeState<T>(select: (state: NodeState) => T): T {
  return useStore(useConnection().store, select);
}

/** The player's controls. Each shows its result at once, without
 * waiting for the node to announce it. */
export function usePlayer() {
  const { client, store } = useConnection();
  const show = store.getState().setPlayback;
  return {
    play: (releaseId: string, trackIndex: number) => client.play(releaseId, trackIndex).then(show),
    pause: () => client.pause().then(show),
    resume: () => client.resume().then(show),
    seek: (positionMs: number) => client.seek(positionMs).then(show),
    next: () => client.nextTrack().then(show),
    previous: () => client.previousTrack().then(show),
    setVolume: (volume: number) => client.setVolume(volume).then(show),
  };
}

export function useLibrary() {
  const node = useNode();
  return useQuery({ queryKey: keys.library, queryFn: () => node.getLibrary() });
}

export function useRelease(id: string) {
  const node = useNode();
  return useQuery({ queryKey: keys.release(id), queryFn: () => node.getRelease(id) });
}

export function useArtist(id: string) {
  const node = useNode();
  return useQuery({ queryKey: keys.artist(id), queryFn: () => node.getArtist(id) });
}

export function useOriginStatus() {
  const node = useNode();
  return useQuery({ queryKey: keys.origin, queryFn: () => node.getOriginStatus() });
}

export function useSharingLimits() {
  const node = useNode();
  return useQuery({ queryKey: keys.limits, queryFn: () => node.getSharingLimits() });
}

export function useSharingUsage() {
  const node = useNode();
  return useQuery({ queryKey: keys.usage, queryFn: () => node.getSharingUsage() });
}

export function useIdentity() {
  const node = useNode();
  return useQuery({ queryKey: keys.identity, queryFn: () => node.getIdentity() });
}

export function usePinArtist() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (change: { artistId: string; pinned: boolean }) =>
      change.pinned ? node.pinArtist(change.artistId) : node.unpinArtist(change.artistId),
    onSuccess: () => {
      void queries.invalidateQueries({ queryKey: keys.library });
      void queries.invalidateQueries({ queryKey: ["release"] });
      void queries.invalidateQueries({ queryKey: ["artist"] });
    },
  });
}

/** What is new from what the user follows. */
export function useFrontPage() {
  const node = useNode();
  // Under the library's key, so that whatever changes the library
  // also asks for this again.
  return useQuery({
    queryKey: [...keys.library, "front"] as const,
    queryFn: () => node.getFrontPage(),
  });
}

export function useFollowArtist() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (change: { artistId: string; followed: boolean }) =>
      change.followed ? node.followArtist(change.artistId) : node.unfollowArtist(change.artistId),
    onSuccess: () => {
      void queries.invalidateQueries({ queryKey: keys.library });
      void queries.invalidateQueries({ queryKey: ["artist"] });
    },
  });
}

/** Puts a release on the shelf, or takes it off. */
export function useKeepRelease() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (change: { releaseId: string; kept: boolean }) =>
      change.kept ? node.keepRelease(change.releaseId) : node.unkeepRelease(change.releaseId),
    onSuccess: () => {
      void queries.invalidateQueries({ queryKey: keys.library });
      void queries.invalidateQueries({ queryKey: ["release"] });
    },
  });
}

/** Searches everything this device knows. Nothing leaves it. */
export function useSearch(query: string) {
  const node = useNode();
  return useQuery({
    queryKey: ["search", query] as const,
    queryFn: () => node.search(query),
    enabled: query.trim() !== "",
    placeholderData: (previous) => previous,
  });
}

/** Removes music from this device, at once: a release, or everything of an artist. */
export function useRemoveFromDevice() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: async (what: { releaseId: string } | { artistId: string }): Promise<null> => {
      if ("releaseId" in what) await node.removeRelease(what.releaseId);
      else await node.removeArtist(what.artistId);
      return null;
    },
    onSuccess: () => {
      void queries.invalidateQueries({ queryKey: keys.library });
      void queries.invalidateQueries({ queryKey: ["release"] });
      void queries.invalidateQueries({ queryKey: ["artist"] });
      void queries.invalidateQueries({ queryKey: ["sharing"] });
    },
  });
}

/** Reads a link somebody pasted. */
export function useOpenLink() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (link: string) => node.openLink(link),
    onSuccess: (opened) => {
      // The server's page is next: it need not ask again.
      if (opened.type === "server") {
        queries.setQueryData(keys.server(opened.data.summary.link), opened.data);
      }
    },
  });
}

/** A music server's page, by the server's link. */
export function useServer(link: string) {
  const node = useNode();
  return useQuery({
    queryKey: keys.server(link),
    queryFn: async () => {
      // A server this device follows is shown from what the node knows
      // of it; any other has to be asked.
      const followed = (await node.getServers()).find((server) => server.link === link);
      if (followed) return node.getServer(followed.id);
      const opened = await node.openLink(link);
      if (opened.type !== "server") throw new Error("That link is to a release, not a server.");
      return opened.data;
    },
  });
}

/** Adds a server to the ones this device follows, or removes it. */
export function useFollowServer() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (change: { id: string; link: string; added: boolean }) =>
      change.added ? node.addServer(change.link) : node.removeServer(change.id),
    onSuccess: () => {
      void queries.invalidateQueries({ queryKey: keys.library });
      void queries.invalidateQueries({ queryKey: ["server"] });
    },
  });
}

export function usePairOrigin() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (code: string | null) => (code === null ? node.unpairOrigin() : node.pairOrigin(code)),
    onSuccess: (status) => queries.setQueryData(keys.origin, status),
  });
}

/** Joins a server as the artist, with an invite link. */
export function useJoinServer() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (invite: string) => node.joinServer(invite),
    onSuccess: (status) => {
      queries.setQueryData(keys.origin, status);
      void queries.invalidateQueries({ queryKey: keys.library });
    },
  });
}

/** What the artist says of themselves, to edit. */
export function useArtistPage() {
  const node = useNode();
  return useQuery({ queryKey: keys.page, queryFn: () => node.getArtistPage() });
}

/** Signs and sends the artist's page. Public from then on. */
export function useSetArtistPage() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (page: ArtistPage) => node.setArtistPage(page),
    onSuccess: (page) => {
      queries.setQueryData(keys.page, page);
      void queries.invalidateQueries({ queryKey: ["artist"] });
      void queries.invalidateQueries({ queryKey: ["release"] });
    },
  });
}

export function useSetSharingLimits() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (limits: SharingLimits) => node.setSharingLimits(limits),
    onSuccess: (limits) => queries.setQueryData(keys.limits, limits),
  });
}

/** The servers this app runs. */
export function useOperatedServers() {
  const node = useNode();
  return useQuery({ queryKey: keys.operated, queryFn: () => node.getOperatedServers() });
}

export function usePairOperator() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (input: { address: string; code: string }) =>
      node.pairOperator(input.address, input.code),
    onSuccess: () => queries.invalidateQueries({ queryKey: keys.operated }),
  });
}

/** How a server this app runs is doing: asked of the server, and asked
 * again every half minute while it is on screen. */
export function useOperatorOverview(serverId: string) {
  const node = useNode();
  return useQuery({
    queryKey: keys.overview(serverId),
    queryFn: () => node.getOperatorOverview(serverId),
    refetchInterval: 30_000,
    retry: false,
  });
}

export function useSetServerProfile(serverId: string) {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (profile: ServerProfileInput) => node.setServerProfile(serverId, profile),
    onSuccess: (overview) => queries.setQueryData(keys.overview(serverId), overview),
  });
}

export function useCreateInvite(serverId: string) {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (input: { note: string; days: number }) =>
      node.createInvite(serverId, input.note, input.days),
    onSuccess: () => queries.invalidateQueries({ queryKey: keys.overview(serverId) }),
  });
}

export function useRevokeInvite(serverId: string) {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (inviteId: string) => node.revokeInvite(serverId, inviteId),
    onSuccess: (overview) => queries.setQueryData(keys.overview(serverId), overview),
  });
}

export function useQuality() {
  const node = useNode();
  return useQuery({ queryKey: keys.quality, queryFn: () => node.getQuality() });
}

export function useSetQuality() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (quality: Quality) => node.setQuality(quality),
    onSuccess: (quality) => queries.setQueryData(keys.quality, quality),
  });
}

export function useCreateIdentity() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => node.createIdentity(name),
    onSuccess: (identity) => queries.setQueryData(keys.identity, identity),
  });
}

export function useConfirmBackup() {
  const node = useNode();
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (words: string[]) => node.confirmRecoveryBackup(words),
    onSuccess: (identity) => queries.setQueryData(keys.identity, identity),
  });
}
