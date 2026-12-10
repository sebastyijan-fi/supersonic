import {
  describeError,
  formatBytes,
  normalizePairingCode,
  useJoinServer,
  useOriginStatus,
  usePairOrigin,
} from "@supersonic/client-core";
import { AlertDialog } from "radix-ui";
import { useState, type FormEvent } from "react";

import { Loading, Notice } from "../components/ui";

export function Server() {
  const origin = useOriginStatus();
  const pair = usePairOrigin();
  const join = useJoinServer();
  const [invite, setInvite] = useState("");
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
        <h2>Join with an invite</h2>
        <p>
          Whoever runs the server sends you an invite link. Paste it here. It works once, for
          you.
        </p>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            join.mutate(invite.trim(), { onSuccess: () => setInvite("") });
          }}
          className="inline-form"
        >
          <label htmlFor="invite">Invite link</label>
          <input
            id="invite"
            className="wide"
            value={invite}
            onChange={(event) => setInvite(event.target.value)}
            placeholder="https://…#invite=…"
            autoComplete="off"
            spellCheck={false}
            required
          />
          <button type="submit" className="primary" disabled={join.isPending}>
            {join.isPending ? "Joining…" : "Join"}
          </button>
        </form>
        {join.error ? (
          <Notice kind="error">
            {(join.error as { kind?: string }).kind === "originOffline"
              ? "That server is not answering. Try again in a while; the invite is not used up."
              : describeError(join.error)}
          </Notice>
        ) : null}
        <p className="muted">
          The invite goes to that server and nowhere else. Your keys and your backup words never
          leave this computer: the server only ever receives finished, signed releases.
        </p>
        <h2>Or pair with a code</h2>
        <p className="muted">For a server you installed yourself, from its command line.</p>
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
