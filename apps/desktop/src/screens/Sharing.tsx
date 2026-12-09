import {
  checkLimits,
  describeError,
  formatBytes,
  formatMinuteOfDay,
  parseMinuteOfDay,
  problemsFor,
  useQuality,
  useSetQuality,
  useSetSharingLimits,
  useSharingLimits,
  useSharingUsage,
  type SharingLimits,
} from "@supersonic/client-core";
import { Switch } from "radix-ui";
import { useState, type FormEvent } from "react";

import { Bar, Loading, Notice, Problems } from "../components/ui";

const GB = 1e9;
const PAUSED = {
  quietHours: "Paused: it is quiet hours.",
  notOnWifi: "Paused: this computer is not on Wi-Fi or a wired network.",
  uploadCapReached: "Paused: this month's upload limit is used up.",
};

function Form(props: { saved: SharingLimits }) {
  const save = useSetSharingLimits();
  const [limits, setLimits] = useState(props.saved);
  const [start, setStart] = useState(formatMinuteOfDay(props.saved.quietHours?.startMinute ?? 23 * 60));
  const [end, setEnd] = useState(formatMinuteOfDay(props.saved.quietHours?.endMinute ?? 7 * 60));
  const quiet = limits.quietHours !== null;

  const built: SharingLimits = {
    ...limits,
    quietHours: quiet
      ? { startMinute: parseMinuteOfDay(start) ?? 0, endMinute: parseMinuteOfDay(end) ?? 0 }
      : null,
  };
  const problems = checkLimits(built);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (problems.length === 0) save.mutate(built);
  };

  return (
    <form onSubmit={submit} className="form">
      <label htmlFor="storage">Storage limit (GB)</label>
      <input
        id="storage"
        type="number"
        min={1}
        step={1}
        value={Number.isFinite(limits.storageCapBytes) ? limits.storageCapBytes / GB : ""}
        onChange={(event) =>
          setLimits({ ...limits, storageCapBytes: Math.round(event.target.valueAsNumber * GB) })
        }
      />
      <Problems problems={problemsFor(problems, "storageCapBytes")} />

      <label htmlFor="upload">Upload limit per month (GB)</label>
      <input
        id="upload"
        type="number"
        min={0}
        step={1}
        value={Number.isFinite(limits.monthlyUploadCapBytes) ? limits.monthlyUploadCapBytes / GB : ""}
        onChange={(event) =>
          setLimits({ ...limits, monthlyUploadCapBytes: Math.round(event.target.valueAsNumber * GB) })
        }
      />
      <Problems problems={problemsFor(problems, "monthlyUploadCapBytes")} />

      <div className="switch-row">
        <Switch.Root
          id="wifi"
          className="switch"
          checked={limits.wifiOnly}
          onCheckedChange={(wifiOnly) => setLimits({ ...limits, wifiOnly })}
        >
          <Switch.Thumb className="switch-thumb" />
        </Switch.Root>
        <label htmlFor="wifi">Share only on Wi-Fi or a wired network</label>
      </div>

      <div className="switch-row">
        <Switch.Root
          id="quiet"
          className="switch"
          checked={quiet}
          onCheckedChange={(on) =>
            setLimits({ ...limits, quietHours: on ? { startMinute: 0, endMinute: 0 } : null })
          }
        >
          <Switch.Thumb className="switch-thumb" />
        </Switch.Root>
        <label htmlFor="quiet">Quiet hours: share nothing at these times</label>
      </div>
      {quiet ? (
        <div className="inline-form">
          <label htmlFor="quiet-start">From</label>
          <input id="quiet-start" type="time" value={start} onChange={(e) => setStart(e.target.value)} />
          <label htmlFor="quiet-end">to</label>
          <input id="quiet-end" type="time" value={end} onChange={(e) => setEnd(e.target.value)} />
        </div>
      ) : null}
      <Problems problems={problemsFor(problems, "quietHours")} />

      <div className="actions">
        <button type="submit" className="primary" disabled={problems.length > 0 || save.isPending}>
          Save limits
        </button>
      </div>
      {save.isSuccess ? <Notice kind="ok">Saved.</Notice> : null}
      {save.error ? <Notice kind="error">{describeError(save.error)}</Notice> : null}
    </form>
  );
}

function QualityChoice() {
  const quality = useQuality();
  const set = useSetQuality();
  if (!quality.data) return null;
  return (
    <section aria-labelledby="quality">
      <h2 id="quality">Sound quality</h2>
      <div className="switch-row">
        <Switch.Root
          id="data-saver"
          className="switch"
          checked={quality.data === "dataSaver"}
          disabled={set.isPending}
          onCheckedChange={(on) => set.mutate(on ? "dataSaver" : "standard")}
        >
          <Switch.Thumb className="switch-thumb" />
        </Switch.Root>
        <label htmlFor="data-saver">Data saver: half the data, slightly less detail</label>
      </div>
      <p>Applies from the next track. Music already here in the other quality is kept.</p>
      {set.error ? <Notice kind="error">{describeError(set.error)}</Notice> : null}
    </section>
  );
}

export function Sharing() {
  const limits = useSharingLimits();
  const usage = useSharingUsage();
  if (!limits.data || !usage.data) return <Loading error={limits.error ?? usage.error} />;

  return (
    <div>
      <h1>Sharing</h1>
      <p>
        This computer passes music on to other listeners. That is what keeps artists’ costs low.
        You decide how much.
      </p>

      <section aria-labelledby="usage">
        <h2 id="usage">Right now</h2>
        <Notice kind={usage.data.paused ? "warning" : "ok"}>
          {usage.data.paused
            ? PAUSED[usage.data.paused]
            : `Sharing with ${usage.data.peersConnected} ${usage.data.peersConnected === 1 ? "device" : "devices"}.`}
        </Notice>
        <p>
          Storage: {formatBytes(usage.data.storageUsedBytes)} of{" "}
          {formatBytes(limits.data.storageCapBytes)}
        </p>
        <Bar value={usage.data.storageUsedBytes} max={limits.data.storageCapBytes} label="Storage used" />
        <p>
          Uploaded this month: {formatBytes(usage.data.uploadedBytesThisMonth)} of{" "}
          {formatBytes(limits.data.monthlyUploadCapBytes)}
        </p>
        <Bar
          value={usage.data.uploadedBytesThisMonth}
          max={limits.data.monthlyUploadCapBytes}
          label="Uploaded this month"
        />
      </section>

      <section aria-labelledby="limits">
        <h2 id="limits">Limits</h2>
        <Form saved={limits.data} />
      </section>

      <QualityChoice />
    </div>
  );
}
