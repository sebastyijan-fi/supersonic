// The node, as every app sees it: one interface for all commands and
// events. The desktop app implements it over Tauri; the mobile app will
// over its own bindings. See docs/spec/desktop-contract.md.
import type {
  ArtistDetails,
  ArtistSummary,
  Draft,
  DraftInput,
  FolderDraft,
  ArtistPage,
  IdentityStatus,
  Library,
  NodeError,
  NodeEvent,
  Opened,
  OriginStatus,
  PlaybackState,
  RecoveryBackup,
  ReleaseDetails,
  ServerDetails,
  ServerSummary,
  FrontPage,
  Quality,
  ReleaseSummary,
  SearchResults,
  NewInvite,
  OperatedServer,
  OperatorOverview,
  ServerProfileInput,
  SharingLimits,
  SharingUsage,
  Validation,
} from "./types";

export interface NodeClient {
  getLibrary(): Promise<Library>;
  getRelease(releaseId: string): Promise<ReleaseDetails>;
  getArtist(artistId: string): Promise<ArtistDetails>;

  play(releaseId: string, trackIndex: number): Promise<PlaybackState>;
  pause(): Promise<PlaybackState>;
  resume(): Promise<PlaybackState>;
  seek(positionMs: number): Promise<PlaybackState>;
  nextTrack(): Promise<PlaybackState>;
  previousTrack(): Promise<PlaybackState>;
  setVolume(volume: number): Promise<PlaybackState>;
  getPlayback(): Promise<PlaybackState>;

  pinArtist(artistId: string): Promise<ArtistSummary>;
  unpinArtist(artistId: string): Promise<ArtistSummary>;
  removeRelease(releaseId: string): Promise<ReleaseSummary>;
  followArtist(artistId: string): Promise<ArtistSummary>;
  unfollowArtist(artistId: string): Promise<ArtistSummary>;
  getFrontPage(): Promise<FrontPage>;
  keepRelease(releaseId: string): Promise<ReleaseSummary>;
  unkeepRelease(releaseId: string): Promise<ReleaseSummary>;
  search(query: string): Promise<SearchResults>;
  removeArtist(artistId: string): Promise<ArtistSummary>;

  readFolder(path: string): Promise<FolderDraft>;
  createDraft(input: DraftInput): Promise<Draft>;
  updateDraft(draftId: string, input: DraftInput): Promise<Draft>;
  validateDraft(draftId: string): Promise<Validation>;
  publishDraft(draftId: string): Promise<null>;
  discardDraft(draftId: string): Promise<null>;

  pairOrigin(code: string): Promise<OriginStatus>;
  joinServer(invite: string): Promise<OriginStatus>;
  unpairOrigin(): Promise<OriginStatus>;
  getOriginStatus(): Promise<OriginStatus>;

  getSharingLimits(): Promise<SharingLimits>;
  setSharingLimits(limits: SharingLimits): Promise<SharingLimits>;
  getSharingUsage(): Promise<SharingUsage>;

  openLink(link: string): Promise<Opened>;
  addServer(link: string): Promise<ServerDetails>;
  getServers(): Promise<ServerSummary[]>;
  getServer(id: string): Promise<ServerDetails>;
  removeServer(id: string): Promise<null>;
  getOperatedServers(): Promise<OperatedServer[]>;
  pairOperator(address: string, code: string): Promise<OperatedServer>;
  getOperatorOverview(serverId: string): Promise<OperatorOverview>;
  setServerProfile(serverId: string, profile: ServerProfileInput): Promise<OperatorOverview>;
  createInvite(serverId: string, note: string, days: number): Promise<NewInvite>;
  revokeInvite(serverId: string, inviteId: string): Promise<OperatorOverview>;
  getQuality(): Promise<Quality>;
  setQuality(quality: Quality): Promise<Quality>;

  /** What the artist says of themselves, to edit. */
  getArtistPage(): Promise<ArtistPage>;
  /** Replaces it: signed here, sent to the artist's server, public. */
  setArtistPage(page: ArtistPage): Promise<ArtistPage>;

  getIdentity(): Promise<IdentityStatus>;
  createIdentity(name: string): Promise<IdentityStatus>;
  exportRecoveryBackup(): Promise<RecoveryBackup>;
  confirmRecoveryBackup(words: string[]): Promise<IdentityStatus>;

  /** Calls `listener` for everything the node says without being asked.
   * Resolves, once listening, to a function that stops it. */
  subscribe(listener: (event: NodeEvent) => void): Promise<() => void>;
}

const KINDS = new Set<NodeError["kind"]>([
  "notFound",
  "invalid",
  "noIdentity",
  "identityExists",
  "backupRequired",
  "backupCheckFailed",
  "noOrigin",
  "originOffline",
  "pairingRejected",
  "busy",
  "unavailable",
  "notALink",
  "noCatalogue",
  "notOperator",
  "badInvite",
]);

/** Whether something thrown by a command is one of the node's own errors
 * (and not, say, the app failing to reach the node at all). */
export function isNodeError(thrown: unknown): thrown is NodeError {
  return (
    typeof thrown === "object" &&
    thrown !== null &&
    "kind" in thrown &&
    KINDS.has((thrown as { kind: NodeError["kind"] }).kind)
  );
}

/** An error, in words for the person at the screen. */
export function describeError(thrown: unknown): string {
  if (!isNodeError(thrown)) {
    return thrown instanceof Error ? thrown.message : "Something went wrong.";
  }
  switch (thrown.kind) {
    case "notFound":
      return `Not found: ${thrown.what}.`;
    case "invalid":
      return thrown.problems.map((problem) => problem.message).join(" ");
    case "noIdentity":
      return "Create your artist identity first.";
    case "identityExists":
      return "You already have an artist identity.";
    case "backupRequired":
      return "Write down your backup words first.";
    case "backupCheckFailed":
      return "Those are not the right words. Check your backup and try again.";
    case "noOrigin":
      return "No server is paired.";
    case "originOffline":
      return "Your server is not answering.";
    case "pairingRejected":
      return "Your server did not accept that code. Codes work once and expire: get a new one.";
    case "busy":
      return `Not now: ${thrown.what}.`;
    case "unavailable":
      return "Nobody has that track right now.";
    case "noCatalogue":
      return "That server answers, but lists no music.";
    case "notOperator":
      return "This app does not run that server. If it used to, the server was reset: pair again with a new operator code.";
    case "badInvite":
      return "That invite cannot be used: it was used already, revoked, or its time is up.";
    case "notALink":
      // The node says why, in words: "a link begins with https://".
      return `${thrown.message.charAt(0).toUpperCase()}${thrown.message.slice(1)}.`;
  }
}

/** The same for a link somebody pasted. There, the server that does not
 * answer is somebody else's, and what is not found is a release. */
export function describeLinkError(thrown: unknown): string {
  if (isNodeError(thrown)) {
    if (thrown.kind === "originOffline") {
      return "That server is not answering. Check the link, or try again later.";
    }
    if (thrown.kind === "notFound") return "That server does not list this release.";
    if (thrown.kind === "noCatalogue") {
      return "That server answers, but lists no music. It may need an update.";
    }
  }
  return describeError(thrown);
}
