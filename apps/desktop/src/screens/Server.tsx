import {
  describeError,
  formatBytes,
  normalizePairingCode,
  useOriginStatus,
  usePairOrigin,
} from "@supersonic/client-core";
import { AlertDialog } from "radix-ui";
import { useState, type FormEvent } from "react";

import { Loading, Notice } from "../components/ui";

export function Server() {
  const origin = useOriginStatus();
  const pair = usePairOrigin();
  const [code, setCode] = useState("");
  const [malformed, setMalformed] = useState(false);
  if (!origin.data) return <Loading error={origin.error} />;
  const status = origin.data;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const normal = normalizePairingCode(code);
    setMalformed(normal === null);
    if (normal) pair.mutate(normal, { onSuccess: () => setCode("") });
  };

  if (!status.paired) {
    return (
      <div>
        <h1>Your server</h1>
        <p>
          Your music is served from a server of your own. Supersonic hosts no audio: when no
          listener nearby has a track, your server is what answers.
        </p>
        <ol>
          <li>Install Supersonic on your server. It prints a one-time pairing code.</li>
          <li>Enter the code here.</li>
        </ol>
        <p className="muted">
          Your keys stay on this computer. The server only ever receives finished, signed
          releases.
        </p>
        <form onSubmit={submit} className="inline-form">
          <label htmlFor="code">Pairing code</label>
          <input
            id="code"
            value={code}
            onChange={(event) => setCode(event.target.value)}
            placeholder="ABCD-1234"
            autoComplete="off"
            spellCheck={false}
          />
          <button type="submit" className="primary" disabled={pair.isPending}>
            Pair
          </button>
        </form>
        {malformed ? <Notice kind="error">A pairing code looks like ABCD-1234.</Notice> : null}
        {pair.error ? <Notice kind="error">{describeError(pair.error)}</Notice> : null}
      </div>
    );
  }

  return (
    <div>
      <h1>Your server</h1>
      <Notice kind={status.online ? "ok" : "warning"}>
        {status.online
          ? `${status.name} is online.`
          : `${status.name} is not answering. Listeners can still get your music from each other, but a new release cannot go out until it is back.`}
      </Notice>
      <dl className="facts">
        <dt>Last answered</dt>
        <dd>
          {status.lastSeen === null ? "Never" : new Date(status.lastSeen * 1000).toLocaleString()}
        </dd>
        <dt>Releases served</dt>
        <dd>{status.releasesServed}</dd>
        <dt>Traffic this month</dt>
        <dd>{formatBytes(status.trafficBytesThisMonth)}</dd>
      </dl>

      <AlertDialog.Root>
        <AlertDialog.Trigger asChild>
          <button type="button">Unpair this server</button>
        </AlertDialog.Trigger>
        <AlertDialog.Portal>
          <AlertDialog.Overlay className="overlay" />
          <AlertDialog.Content className="dialog">
            <AlertDialog.Title>Unpair {status.name}?</AlertDialog.Title>
            <AlertDialog.Description>
              This app will stop sending releases to it. What it already serves stays there
              until you remove it from the server itself.
            </AlertDialog.Description>
            <div className="actions">
              <AlertDialog.Cancel asChild>
                <button type="button">Keep it</button>
              </AlertDialog.Cancel>
              <AlertDialog.Action asChild>
                <button type="button" className="danger" onClick={() => pair.mutate(null)}>
                  Unpair
                </button>
              </AlertDialog.Action>
            </div>
          </AlertDialog.Content>
        </AlertDialog.Portal>
      </AlertDialog.Root>
    </div>
  );
}
