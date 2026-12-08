// The node, over the app's own channel to it: the generated bindings.
import type { NodeClient } from "@supersonic/client-core";
import { commands, events } from "@supersonic/client-core/bindings";

export const tauriClient: NodeClient = {
  getLibrary: () => commands.getLibrary(),
  getRelease: (releaseId) => commands.getRelease(releaseId),
  play: (releaseId, trackIndex) => commands.play(releaseId, trackIndex),
  pause: () => commands.pause(),
  resume: () => commands.resume(),
  seek: (positionMs) => commands.seek(positionMs),
  nextTrack: () => commands.nextTrack(),
  previousTrack: () => commands.previousTrack(),
  setVolume: (volume) => commands.setVolume(volume),
  getPlayback: () => commands.getPlayback(),
  pinArtist: (artistId) => commands.pinArtist(artistId),
  unpinArtist: (artistId) => commands.unpinArtist(artistId),
  createDraft: (input) => commands.createDraft(input),
  updateDraft: (draftId, input) => commands.updateDraft(draftId, input),
  validateDraft: (draftId) => commands.validateDraft(draftId),
  publishDraft: (draftId) => commands.publishDraft(draftId),
  discardDraft: (draftId) => commands.discardDraft(draftId),
  pairOrigin: (code) => commands.pairOrigin(code),
  unpairOrigin: () => commands.unpairOrigin(),
  getOriginStatus: () => commands.getOriginStatus(),
  getSharingLimits: () => commands.getSharingLimits(),
  setSharingLimits: (limits) => commands.setSharingLimits(limits),
  getSharingUsage: () => commands.getSharingUsage(),
  getIdentity: () => commands.getIdentity(),
  createIdentity: (name) => commands.createIdentity(name),
  exportRecoveryBackup: () => commands.exportRecoveryBackup(),
  confirmRecoveryBackup: (words) => commands.confirmRecoveryBackup(words),
  subscribe: (listener) => events.emitted.listen((event) => listener(event.payload)),
};
