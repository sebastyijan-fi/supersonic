import {
  checkDraft,
  describeError,
  formatDate,
  isAudioFile,
  isImageFile,
  problemsFor,
  titleFromPath,
  useIdentity,
  useNode,
  useNodeState,
  useOriginStatus,
  type Credit,
  type DraftInput,
  type DraftTrack,
  type PublishRun,
  type PublishStage,
  type ReleaseKind,
  type Validation,
} from "@supersonic/client-core";
import { useEffect, useState } from "react";

import { Bar, Loading, Notice, Problems } from "../components/ui";
import { useFiles } from "../platform";
import { href } from "../router";

const STAGES: { stage: PublishStage; label: string }[] = [
  { stage: "encoding", label: "Encoding" },
  { stage: "hashing", label: "Hashing" },
  { stage: "signing", label: "Signing on this computer" },
  { stage: "pushing", label: "Sending to your server" },
];
const KINDS: { kind: ReleaseKind; label: string }[] = [
  { kind: "single", label: "Single" },
  { kind: "ep", label: "EP" },
  { kind: "album", label: "Album" },
];
const EMPTY: DraftInput = {
  title: "",
  kind: "single",
  credits: [],
  releaseAt: null,
  artworkPath: null,
  tracks: [],
  note: "",
};

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** The value of a datetime-local input, as seconds since 1970. */
function secondsFromLocal(value: string): number | null {
  const time = new Date(value).getTime();
  return value === "" || Number.isNaN(time) ? null : Math.round(time / 1000);
}

function Progress(props: { draftId: string; onAgain: () => void; onBack: () => void }) {
  const seen = useNodeState((state) => state.publish);
  // Until the node has said anything, it is at the very start.
  const run: PublishRun =
    seen && seen.draftId === props.draftId
      ? seen
      : { state: "running", draftId: props.draftId, stage: "encoding", percent: 0 };

  if (run.state === "done") {
    return (
      <div>
        <Notice kind="ok">Published. Your server has it, signed by you.</Notice>
        <div className="actions">
          <a className="button primary" href={href({ name: "release", id: run.releaseId })}>
            Open the release
          </a>
          <button type="button" onClick={props.onAgain}>
            Publish another
          </button>
        </div>
      </div>
    );
  }

  const at = STAGES.findIndex((entry) => entry.stage === run.stage);
  return (
    <div>
      <ol className="stages" aria-label="Publishing stages">
        {STAGES.map((entry, index) => {
          const state = index < at ? "done" : index === at ? "current" : "waiting";
          return (
            <li key={entry.stage} data-state={state} aria-current={state === "current" ? "step" : undefined}>
              <span>
                {entry.label}
                {state === "done" ? " ✓" : ""}
              </span>
              {state === "current" && run.state === "running" ? (
                <Bar value={run.percent} max={100} label={entry.label} />
              ) : null}
            </li>
          );
        })}
      </ol>
      {run.state === "failed" ? (
        <div>
          <Notice kind="error">
            Publishing stopped while {STAGES[at]?.label.toLowerCase()}: {describeError(run.error)}{" "}
            Nothing was released. Your draft is kept.
          </Notice>
          <div className="actions">
            <button type="button" className="primary" onClick={props.onBack}>
              Back to review
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}

export function Publish() {
  const node = useNode();
  const files = useFiles();
  const identity = useIdentity();
  const origin = useOriginStatus();
  const clearPublish = useNodeState((state) => state.clearPublish);

  const [input, setInput] = useState<DraftInput>(EMPTY);
  const [date, setDate] = useState("");
  const [step, setStep] = useState<"edit" | "review" | "progress">("edit");
  const [draftId, setDraftId] = useState<string | null>(null);
  const [validation, setValidation] = useState<Validation | null>(null);
  const [touched, setTouched] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [leftOut, setLeftOut] = useState<string[]>([]);

  // A folder fills the form: what is there is replaced, and everything
  // can be corrected before the review.
  const readFolder = async () => {
    setError(null);
    try {
      const path = await files.chooseFolder();
      if (!path) return;
      const folder = await node.readFolder(path);
      setInput({ ...folder.input, credits: input.credits });
      setLeftOut(folder.lossy);
      setDraftId(null);
      setValidation(null);
    } catch (thrown) {
      setError(describeError(thrown));
    }
  };

  const addFiles = (paths: string[]) =>
    setInput((current) => {
      const audio = paths.filter(
        (path) => isAudioFile(path) && !current.tracks.some((track) => track.path === path),
      );
      const image = paths.find(isImageFile);
      return {
        ...current,
        artworkPath: image ?? current.artworkPath,
        tracks: [...current.tracks, ...audio.map((path) => ({ path, title: titleFromPath(path) }))],
      };
    });

  useEffect(() => files.onDrop(addFiles), [files]);

  if (!identity.data || !origin.data) return <Loading error={identity.error ?? origin.error} />;
  if (!identity.data.exists) {
    return (
      <div>
        <h1>Publish a release</h1>
        <p>To release your own music you first need an artist identity.</p>
        <a className="button primary" href={href({ name: "identity" })}>
          Create your artist identity
        </a>
      </div>
    );
  }

  // A credit row left empty is not a credit.
  const built: DraftInput = {
    ...input,
    credits: input.credits.filter((credit) => credit.name.trim() !== ""),
    releaseAt: secondsFromLocal(date),
  };
  const local = checkDraft(built);
  const shown = touched ? local : [];
  const setTracks = (tracks: DraftTrack[]) => setInput({ ...input, tracks });
  const setCredits = (credits: Credit[]) => setInput({ ...input, credits });
  const move = (from: number, to: number) => {
    const tracks = [...input.tracks];
    const [track] = tracks.splice(from, 1);
    if (track) tracks.splice(to, 0, track);
    setTracks(tracks);
  };

  const review = async () => {
    setTouched(true);
    setError(null);
    if (local.length > 0) return;
    try {
      const draft = draftId
        ? await node.updateDraft(draftId, built)
        : await node.createDraft(built);
      setDraftId(draft.id);
      setValidation(await node.validateDraft(draft.id));
      setStep("review");
    } catch (thrown) {
      setError(describeError(thrown));
    }
  };

  const publish = async () => {
    if (!draftId) return;
    setError(null);
    clearPublish();
    try {
      await node.publishDraft(draftId);
      setStep("progress");
    } catch (thrown) {
      setError(describeError(thrown));
      // What is wrong may have changed since the review.
      setValidation(await node.validateDraft(draftId).catch(() => null));
    }
  };

  const startOver = () => {
    setInput(EMPTY);
    setLeftOut([]);
    setDate("");
    setDraftId(null);
    setValidation(null);
    setTouched(false);
    setStep("edit");
  };

  const originWarning = !origin.data.paired ? (
    <Notice kind="warning">
      No server is paired. <a href={href({ name: "server" })}>Pair your server</a> before
      publishing: it is what serves your music when no listener can.
    </Notice>
  ) : !origin.data.online ? (
    <Notice kind="warning">
      Your server ({origin.data.name}) is not answering.{" "}
      {built.releaseAt
        ? `Make sure it is back before ${formatDate(built.releaseAt)}, or the release will not be available when it comes out.`
        : "A release cannot go out until it is back."}
    </Notice>
  ) : null;

  if (step === "progress" && draftId) {
    return (
      <div>
        <h1>Publishing “{input.title}”</h1>
        <Progress draftId={draftId} onAgain={startOver} onBack={() => void review()} />
      </div>
    );
  }

  if (step === "review" && validation) {
    return (
      <div>
        <h1>Review</h1>
        {originWarning}
        <dl className="facts">
          <dt>Title</dt>
          <dd>{input.title}</dd>
          <dt>Type</dt>
          <dd>{KINDS.find((entry) => entry.kind === input.kind)?.label}</dd>
          <dt>Out on</dt>
          <dd>{built.releaseAt ? new Date(built.releaseAt * 1000).toLocaleString() : "As soon as it is published"}</dd>
          <dt>Cover art</dt>
          <dd>{input.artworkPath ? fileName(input.artworkPath) : "None"}</dd>
          <dt>Tracks</dt>
          <dd>
            <ol>
              {input.tracks.map((track) => (
                <li key={track.path}>
                  {track.title} <span className="muted">({fileName(track.path)})</span>
                </li>
              ))}
            </ol>
          </dd>
          {input.credits.length > 0 ? (
            <>
              <dt>Credits</dt>
              <dd>{input.credits.map((credit) => `${credit.name}: ${credit.role}`).join("; ")}</dd>
            </>
          ) : null}
        </dl>
        <Problems problems={validation.problems.filter((problem) => problem.field !== "origin")} />
        <p className="muted">
          Publishing signs the release with your key on this computer, then sends it to your
          server. A published release cannot be edited, only taken down.
        </p>
        {error ? <Notice kind="error">{error}</Notice> : null}
        <div className="actions">
          <button type="button" onClick={() => setStep("edit")}>
            Back
          </button>
          <button type="button" className="primary" disabled={!validation.ok} onClick={() => void publish()}>
            Publish
          </button>
        </div>
      </div>
    );
  }

  return (
    <div>
      <h1>Publish a release</h1>
      {originWarning}
      <div className="form">
        <div className="dropzone">
          <p>
            Choose the folder your masters are in, drop audio files and cover art anywhere in this
            window, or choose them one by one:
          </p>
          <div className="actions">
            <button type="button" className="primary" onClick={() => void readFolder()}>
              Choose a folder
            </button>
            <button type="button" onClick={() => void files.chooseAudio().then(addFiles)}>
              Choose audio files
            </button>
            <button
              type="button"
              onClick={() => void files.chooseImage().then((path) => path && addFiles([path]))}
            >
              Choose cover art
            </button>
          </div>
          <p className="muted small">
            Lossless audio (WAV, FLAC, AIFF). Cover art as PNG or JPEG. From a folder, titles and
            order come from the files’ tags, and the cover from an image in the folder or in the
            files. Check them below.
          </p>
          {leftOut.length > 0 ? (
            <Notice kind="warning">
              Left out, because {leftOut.length === 1 ? "it is" : "they are"} not lossless:{" "}
              {leftOut.map(fileName).join(", ")}. Publish from the masters.
            </Notice>
          ) : null}
        </div>

        <p>
          Cover art:{" "}
          {input.artworkPath ? <strong>{fileName(input.artworkPath)}</strong> : <span className="muted">none yet</span>}
        </p>
        <Problems problems={problemsFor(shown, "artwork")} />

        <label htmlFor="title">Title</label>
        <input
          id="title"
          value={input.title}
          maxLength={200}
          onChange={(event) => setInput({ ...input, title: event.target.value })}
        />
        <Problems problems={problemsFor(shown, "title")} />

        <label htmlFor="kind">Type</label>
        <select
          id="kind"
          value={input.kind}
          onChange={(event) => setInput({ ...input, kind: event.target.value as ReleaseKind })}
        >
          {KINDS.map((entry) => (
            <option key={entry.kind} value={entry.kind}>
              {entry.label}
            </option>
          ))}
        </select>

        <label htmlFor="date">Out on (leave empty to release now)</label>
        <input id="date" type="datetime-local" value={date} onChange={(event) => setDate(event.target.value)} />

        <fieldset>
          <legend>Tracks, in order</legend>
          {input.tracks.length === 0 ? <p className="muted">No tracks yet.</p> : null}
          <ol className="edit-list">
            {input.tracks.map((track, index) => (
              <li key={track.path}>
                <div className="inline-form">
                  <label htmlFor={`track-${index}`} className="visually-hidden">
                    Title of track {index + 1}
                  </label>
                  <input
                    id={`track-${index}`}
                    value={track.title}
                    onChange={(event) =>
                      setTracks(
                        input.tracks.map((other, at) =>
                          at === index ? { ...other, title: event.target.value } : other,
                        ),
                      )
                    }
                  />
                  <span className="muted small">{fileName(track.path)}</span>
                  <button
                    type="button"
                    aria-label={`Move ${track.title} up`}
                    disabled={index === 0}
                    onClick={() => move(index, index - 1)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    aria-label={`Move ${track.title} down`}
                    disabled={index === input.tracks.length - 1}
                    onClick={() => move(index, index + 1)}
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    aria-label={`Remove ${track.title}`}
                    onClick={() => setTracks(input.tracks.filter((_, at) => at !== index))}
                  >
                    Remove
                  </button>
                </div>
                <Problems problems={problemsFor(shown, `tracks.${index}`)} />
              </li>
            ))}
          </ol>
          <Problems problems={problemsFor(shown, "tracks")} />
        </fieldset>

        <fieldset>
          <legend>Credits</legend>
          {input.credits.map((credit, index) => (
            <div className="inline-form" key={index}>
              <label htmlFor={`credit-name-${index}`} className="visually-hidden">
                Name, credit {index + 1}
              </label>
              <input
                id={`credit-name-${index}`}
                placeholder="Name"
                value={credit.name}
                onChange={(event) =>
                  setCredits(
                    input.credits.map((other, at) =>
                      at === index ? { ...other, name: event.target.value } : other,
                    ),
                  )
                }
              />
              <label htmlFor={`credit-role-${index}`} className="visually-hidden">
                Role, credit {index + 1}
              </label>
              <input
                id={`credit-role-${index}`}
                placeholder="What they did"
                value={credit.role}
                onChange={(event) =>
                  setCredits(
                    input.credits.map((other, at) =>
                      at === index ? { ...other, role: event.target.value } : other,
                    ),
                  )
                }
              />
              <button
                type="button"
                aria-label={`Remove credit ${index + 1}`}
                onClick={() => setCredits(input.credits.filter((_, at) => at !== index))}
              >
                Remove
              </button>
            </div>
          ))}
          <button type="button" onClick={() => setCredits([...input.credits, { name: "", role: "" }])}>
            Add a credit
          </button>
        </fieldset>

        <label htmlFor="note">A note to listeners (optional)</label>
        <textarea
          id="note"
          rows={4}
          value={input.note}
          maxLength={2000}
          onChange={(event) => setInput({ ...input, note: event.target.value })}
        />
        <p className="muted small">
          Shown beside the release: how it was made, who to thank. Public, and signed with the
          release.
        </p>
        <Problems problems={problemsFor(shown, "note")} />

        {error ? <Notice kind="error">{error}</Notice> : null}
        <div className="actions">
          <button type="button" className="primary" onClick={() => void review()}>
            Review
          </button>
        </div>
      </div>
    </div>
  );
}
