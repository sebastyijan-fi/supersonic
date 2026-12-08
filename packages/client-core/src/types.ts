// The contract's types, under the names the Rust side gives them.
//
// They are generated from Rust (see ./generated/bindings.ts and
// docs/spec/desktop-contract.md). Only types are taken from that file
// here, so nothing in client-core depends on Tauri at run time.
export type {
  ArtistSummary,
  Credit,
  Draft_Serialize as Draft,
  DraftInput_Deserialize as DraftInput,
  DraftTrack,
  FetchProgress,
  Held,
  IdentityStatus_Serialize as IdentityStatus,
  Library_Serialize as Library,
  NodeError,
  NodeEvent_Serialize as NodeEvent,
  NowPlaying_Serialize as NowPlaying,
  OriginStatus_Serialize as OriginStatus,
  PlaybackState_Serialize as PlaybackState,
  PlaybackStatus,
  Problem,
  PublishFailed,
  PublishProgress_Serialize as PublishProgress,
  PublishStage,
  QuietHours,
  RecoveryBackup,
  ReleaseDetails_Serialize as ReleaseDetails,
  ReleaseKind,
  ReleaseState,
  ReleaseSummary_Serialize as ReleaseSummary,
  Severity,
  SharingLimits_Serialize as SharingLimits,
  SharingPause,
  SharingUsage_Serialize as SharingUsage,
  Source,
  TrackInfo,
  Validation,
} from "./generated/bindings";
