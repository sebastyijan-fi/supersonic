// Checks the UI can make before asking the node. The node checks again:
// these only save a round trip and let a form say what is wrong as it is
// filled in. They must never be stricter than the node.
import type { DraftInput, Problem, SharingLimits } from "./types";

const AUDIO = ["wav", "flac", "aif", "aiff"];
const IMAGES = ["png", "jpg", "jpeg"];

function extension(path: string): string {
  const dot = path.lastIndexOf(".");
  return dot < 0 ? "" : path.slice(dot + 1).toLowerCase();
}

export const isAudioFile = (path: string) => AUDIO.includes(extension(path));
export const isImageFile = (path: string) => IMAGES.includes(extension(path));

/** A file's name without its folder or extension: a first guess at a
 * track title. Leading track numbers are dropped. */
export function titleFromPath(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf(".");
  return (dot > 0 ? name.slice(0, dot) : name).replace(/^\d+[\s._-]+/, "").trim();
}

const error = (field: string, message: string): Problem => ({ field, message, severity: "error" });

/** What is wrong with a draft, as far as can be told without the node. */
export function checkDraft(input: DraftInput): Problem[] {
  const problems: Problem[] = [];
  if (input.title.trim() === "") problems.push(error("title", "Give the release a title."));
  if (!input.artworkPath) problems.push(error("artwork", "Add cover art (PNG or JPEG)."));
  else if (!isImageFile(input.artworkPath))
    problems.push(error("artwork", "Cover art has to be a PNG or JPEG file."));
  if (input.tracks.length === 0) problems.push(error("tracks", "Add at least one track."));
  input.tracks.forEach((track, index) => {
    if (track.title.trim() === "")
      problems.push(error(`tracks.${index}`, "Give the track a title."));
    if (!isAudioFile(track.path))
      problems.push(
        error(`tracks.${index}`, "Tracks have to be lossless audio: WAV, FLAC or AIFF."),
      );
  });
  return problems;
}

/** A pairing code as the server prints it: ABCD-1234. */
export function normalizePairingCode(text: string): string | null {
  const code = text.trim().toUpperCase().replace(/\s+/g, "");
  const dashed = /^[A-Z0-9]{8}$/.test(code) ? `${code.slice(0, 4)}-${code.slice(4)}` : code;
  return /^[A-Z0-9]{4}-[A-Z0-9]{4}$/.test(dashed) ? dashed : null;
}

/** What is wrong with sharing limits. */
export function checkLimits(limits: SharingLimits): Problem[] {
  const problems: Problem[] = [];
  if (!(limits.storageCapBytes >= 1e9))
    problems.push(error("storageCapBytes", "Allow at least 1 GB of storage."));
  if (!(limits.monthlyUploadCapBytes >= 0))
    problems.push(error("monthlyUploadCapBytes", "Set an upload limit of 0 GB or more."));
  const hours = limits.quietHours;
  if (hours && hours.startMinute === hours.endMinute)
    problems.push(error("quietHours", "Quiet hours need a start and a different end."));
  return problems;
}

/** An address an artist gave, if it is safe to open: `https` only.
 * Artists choose these, so anything else (`javascript:`, `file:`, plain
 * `http:`) is refused. */
export function safeUrl(url: string): string | null {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" ? parsed.href : null;
  } catch {
    return null;
  }
}

/** The problems about one field. */
export const problemsFor = (problems: Problem[], field: string) =>
  problems.filter((problem) => problem.field === field);
