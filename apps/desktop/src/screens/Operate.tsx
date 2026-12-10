import {
  describeError,
  formatBytes,
  formatDate,
  useCreateInvite,
  useOperatedServers,
  useOperatorOverview,
  usePairOperator,
  useRevokeInvite,
  useSetServerProfile,
  type NewInvite,
  type OperatedServer,
  type OperatorOverview,
  type ServerInvite,
} from "@supersonic/client-core";
import { useState, type FormEvent } from "react";

import { Loading, Notice } from "../components/ui";
import { href } from "../router";

const INVITE_DAYS = 14;

/** Running a server of your own from this app: pairing as its operator,
 * and then what it says of itself, whom it hosts, and invites. Not the
 * artist's "Your server", which is where one's own music goes. */
export function Operate() {
  const servers = useOperatedServers();
  if (!servers.data) return <Loading error={servers.error} />;
  if (servers.data.length === 0) return <Pair first />;
  return (
    <div>
      {servers.data.map((server) => (
        <Area key={server.id} server={server} />
      ))}
      <details>
        <summary>Pair with another server</summary>
        <Pair />
      </details>
    </div>
  );
}

function Pair(props: { first?: boolean }) {
  const pair = usePairOperator();
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    pair.mutate(
      { address: address.trim(), code: code.trim() },
      {
        onSuccess: () => {
          setAddress("");
          setCode("");
        },
      },
    );
  };
  return (
    <div>
      {props.first ? (
        <>
          <h1>Run a server</h1>
          <p className="lede">
            A server keeps music available when no listener nearby has it. You can run one for
            yourself, for friends, or for a scene.
          </p>
          <ol>
            <li>Install Supersonic on a server. When it is done it prints an address and a code.</li>
            <li>Enter both here. From then on you run the server from this app.</li>
          </ol>
        </>
      ) : null}
      <form onSubmit={submit} className="stack-form" aria-label="Pair as operator">
        <label htmlFor="operate-address">Server address</label>
        <input
          id="operate-address"
          className="wide"
          value={address}
          onChange={(event) => setAddress(event.target.value)}
          placeholder="https://… or the address the installer printed"
          autoComplete="off"
          spellCheck={false}
          required
        />
        <label htmlFor="operate-code">Operator code</label>
        <input
          id="operate-code"
          value={code}
          onChange={(event) => setCode(event.target.value)}
          placeholder="ABCD-EFGH-JKLM"
          autoComplete="off"
          spellCheck={false}
          required
        />
        <div>
          <button type="submit" className="primary" disabled={pair.isPending}>
            {pair.isPending ? "Pairing…" : "Pair as operator"}
          </button>
        </div>
      </form>
      {pair.error ? (
        <Notice kind="error">
          {(pair.error as { kind?: string }).kind === "pairingRejected"
            ? "The server did not accept that code. A code works once, for a day, and stops after five wrong tries. For a new one, run “supersonic operator reset” on the server."
            : (pair.error as { kind?: string }).kind === "originOffline"
              ? "That server is not answering. Check the address, and that the server is running."
              : describeError(pair.error)}
        </Notice>
      ) : null}
      <p className="muted small">
        The code is sent only to the server at that address. This app keeps a key of its own for
        the server to know it by; nothing else leaves this computer.
      </p>
    </div>
  );
}

function Area(props: { server: OperatedServer }) {
  const { server } = props;
  const overview = useOperatorOverview(server.id);
  // Held here, above the form: the form starts over when it is saved.
  const save = useSetServerProfile(server.id);
  if (!overview.data) {
    return (
      <section>
        <h1>Your server</h1>
        <p className="label">{server.address}</p>
        {overview.error ? (
          <Notice kind="error">
            {(overview.error as { kind?: string }).kind === "originOffline"
              ? "The server is not answering. It is asked again every half minute."
              : describeError(overview.error)}
          </Notice>
        ) : (
          <p className="muted">Asking the server…</p>
        )}
      </section>
    );
  }
  const data = overview.data;
  return (
    <section>
      <h1>{data.name || "Your server"}</h1>
      <p className="label">{server.address}</p>
      {overview.error ? (
        <Notice kind="warning">The server is not answering right now. This is what it last said.</Notice>
      ) : null}
      <dl className="facts">
        <dt>Software</dt>
        <dd>{data.version}</dd>
        <dt>Up for</dt>
        <dd>{upFor(data.upSecs)}</dd>
        <dt>Link for listeners</dt>
        <dd className="link-text">
          <a href={href({ name: "music-server", link: server.link })}>{server.link}</a>
        </dd>
      </dl>
      {/* Keyed by what the server says, so that the form starts over
          from it when that changes under us. */}
      <Profile
        key={`${data.name}\n${data.description}\n${data.contact}`}
        serverId={server.id}
        overview={data}
        save={save}
        saved={save.isSuccess}
      />
      <Invites serverId={server.id} invites={data.invites} artists={data} />
      <section aria-labelledby={`artists-${server.id}`}>
        <h2 id={`artists-${server.id}`}>Artists</h2>
        {data.artists.length === 0 ? (
          <p className="muted">Nobody publishes here yet. Invite an artist above.</p>
        ) : (
          <ul className="plain-list" aria-label="Artists on this server">
            {data.artists.map((artist) => (
              <li key={artist.artistId}>
                <strong>{artist.name || "No name yet"}</strong>
                <span className="muted">
                  {" "}
                  · {artist.completeCount} of {artist.releaseCount}{" "}
                  {artist.releaseCount === 1 ? "release" : "releases"} stored ·{" "}
                  {formatBytes(artist.bytes)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </section>
  );
}

function upFor(seconds: number): string {
  if (seconds < 3600) return `${Math.max(1, Math.round(seconds / 60))} min`;
  if (seconds < 2 * 86400) return `${Math.round(seconds / 3600)} h`;
  return `${Math.round(seconds / 86400)} days`;
}

function Profile(props: {
  serverId: string;
  overview: OperatorOverview;
  save: ReturnType<typeof useSetServerProfile>;
  saved: boolean;
}) {
  const { overview, save } = props;
  const [name, setName] = useState(overview.name);
  const [description, setDescription] = useState(overview.description);
  const [contact, setContact] = useState(overview.contact);
  const changed =
    name !== overview.name || description !== overview.description || contact !== overview.contact;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    save.mutate({ name, description, contact });
  };
  const id = `profile-${props.serverId}`;
  return (
    <section aria-labelledby={id}>
      <h2 id={id}>What it says of itself</h2>
      {overview.contact === "" ? (
        <Notice kind="warning">
          Give the server a name and a contact for notices. It works without, for people who have
          its link, but nothing will list it publicly.
        </Notice>
      ) : null}
      <form onSubmit={submit} className="stack-form">
        <label htmlFor={`${id}-name`}>Name</label>
        <input
          id={`${id}-name`}
          value={name}
          onChange={(event) => setName(event.target.value)}
          maxLength={80}
          required
        />
        <label htmlFor={`${id}-description`}>Description</label>
        <textarea
          id={`${id}-description`}
          value={description}
          onChange={(event) => setDescription(event.target.value)}
          rows={3}
          maxLength={1000}
        />
        <label htmlFor={`${id}-contact`}>Contact for notices</label>
        <input
          id={`${id}-contact`}
          className="wide"
          value={contact}
          onChange={(event) => setContact(event.target.value)}
          placeholder="notices@example.org or https://…"
          autoComplete="off"
          spellCheck={false}
          required
        />
        <p className="muted small">
          Public: anyone who sees the server sees this. It is where somebody writes about what the
          server hosts. Use an address made for the purpose.
        </p>
        <div>
          <button type="submit" className="primary" disabled={!changed || save.isPending}>
            {save.isPending ? "Saving…" : "Save"}
          </button>
          {props.saved && !changed ? <span role="status"> Saved.</span> : null}
        </div>
      </form>
      {save.error ? <Notice kind="error">{describeError(save.error)}</Notice> : null}
    </section>
  );
}

function Invites(props: { serverId: string; invites: ServerInvite[]; artists: OperatorOverview }) {
  const create = useCreateInvite(props.serverId);
  const revoke = useRevokeInvite(props.serverId);
  const [note, setNote] = useState("");
  const [made, setMade] = useState<NewInvite | null>(null);
  const [copied, setCopied] = useState<boolean | null>(null);
  const names = new Map(props.artists.artists.map((artist) => [artist.artistId, artist.name]));
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setCopied(null);
    create.mutate(
      { note: note.trim(), days: INVITE_DAYS },
      {
        onSuccess: (invite) => {
          setMade(invite);
          setNote("");
        },
      },
    );
  };
  const copy = () => {
    if (!made) return;
    navigator.clipboard.writeText(made.link).then(
      () => setCopied(true),
      () => setCopied(false),
    );
  };
  const id = `invites-${props.serverId}`;
  return (
    <section aria-labelledby={id}>
      <h2 id={id}>Invites</h2>
      <p>
        An invite lets one artist publish on this server. It is a link: send it to them yourself.
        It works once and for {INVITE_DAYS} days.
      </p>
      <form onSubmit={submit} className="inline-form">
        <label htmlFor={`${id}-note`}>Who is it for?</label>
        <input
          id={`${id}-note`}
          value={note}
          onChange={(event) => setNote(event.target.value)}
          placeholder="A note for yourself"
          maxLength={80}
        />
        <button type="submit" disabled={create.isPending}>
          {create.isPending ? "Making…" : "Create invite"}
        </button>
      </form>
      {create.error ? <Notice kind="error">{describeError(create.error)}</Notice> : null}
      {made ? (
        <div className="invite-made" role="status">
          <p>
            <strong>Invite link.</strong> Shown this once: the server keeps no copy. Whoever has
            it can join as one artist, so send it privately.
          </p>
          <p className="link-text" aria-label="Invite link">
            {made.link}
          </p>
          <div className="actions">
            <button type="button" className="primary" onClick={copy}>
              Copy link
            </button>
            <button type="button" onClick={() => setMade(null)}>
              Done
            </button>
            {copied ? <span role="status">Copied.</span> : null}
          </div>
          {copied === false ? (
            <Notice kind="error">The link could not be copied. Select it above and copy it.</Notice>
          ) : null}
        </div>
      ) : null}
      {props.invites.length === 0 ? (
        <p className="muted">No invites yet.</p>
      ) : (
        <ul className="plain-list" aria-label="Invites">
          {props.invites.map((invite) => (
            <li key={invite.id}>
              <strong>{invite.note || "No note"}</strong>
              <span className="muted">
                {" · "}
                {invite.usedBy
                  ? `used by ${names.get(invite.usedBy) || "an artist"}`
                  : invite.lapsed
                    ? "ran out unused"
                    : `open until ${formatDate(invite.expiresAt)}`}
              </span>
              {!invite.usedBy && !invite.lapsed ? (
                <>
                  {" "}
                  <button
                    type="button"
                    className="quiet"
                    disabled={revoke.isPending}
                    onClick={() => revoke.mutate(invite.id)}
                    aria-label={`Revoke the invite ${invite.note || invite.id}`}
                  >
                    Revoke
                  </button>
                </>
              ) : null}
            </li>
          ))}
        </ul>
      )}
      {revoke.error ? <Notice kind="error">{describeError(revoke.error)}</Notice> : null}
    </section>
  );
}
