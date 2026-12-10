import {
  describeError,
  formatDate,
  useConfirmBackup,
  useCreateIdentity,
  useIdentity,
  useNode,
  type RecoveryBackup,
} from "@supersonic/client-core";
import { QRCodeSVG } from "qrcode.react";
import { useEffect, useState, type FormEvent } from "react";

import { Loading, Notice } from "../components/ui";

function Create() {
  const create = useCreateIdentity();
  const [name, setName] = useState("");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    create.mutate(name);
  };
  return (
    <div>
      <h1>Artist identity</h1>
      <p>
        To release your own music you need an artist identity. It is made on this computer and
        nobody else holds a copy: not your server, and not Supersonic.
      </p>
      <p>
        Right after creating it you will write down twelve backup words. That step cannot be
        skipped.
      </p>
      <form onSubmit={submit} className="inline-form">
        <label htmlFor="artist-name">Artist name</label>
        <input
          id="artist-name"
          value={name}
          maxLength={80}
          onChange={(event) => setName(event.target.value)}
        />
        <button type="submit" className="primary" disabled={name.trim() === "" || create.isPending}>
          Create identity
        </button>
      </form>
      {create.error ? <Notice kind="error">{describeError(create.error)}</Notice> : null}
    </div>
  );
}

/** The page to print: everything needed to recover, and nothing else. */
function Sheet(props: { backup: RecoveryBackup }) {
  const { backup } = props;
  return (
    <section className="sheet" aria-label="Backup sheet">
      <h2>Supersonic backup words</h2>
      <p>
        Artist: <strong>{backup.name}</strong> · Created {formatDate(backup.createdAt)}
      </p>
      <ol className="words">
        {backup.words.map((word, index) => (
          <li key={index}>{word}</li>
        ))}
      </ol>
      <QRCodeSVG value={backup.qrPayload} size={160} title="Backup words as a QR code" />
      <p className="small">
        Keep this on paper, somewhere safe and private. Anyone who has it can take over this
        artist identity. If it is lost, the identity cannot be recovered.
      </p>
      <p className="small">
        <strong>These are not crypto wallet words.</strong> Never enter them anywhere except
        Supersonic. Supersonic will never ask for them, by email, chat or phone.
      </p>
    </section>
  );
}

function Backup() {
  const node = useNode();
  const confirm = useConfirmBackup();
  // The key lives in this component only: it is not cached, and it is
  // gone when the step is done.
  const [backup, setBackup] = useState<RecoveryBackup | null>(null);
  const [failed, setFailed] = useState<unknown>(null);
  const [kept, setKept] = useState(false);
  const [checking, setChecking] = useState(false);
  const [answers, setAnswers] = useState<string[]>([]);

  useEffect(() => {
    let over = false;
    node.exportRecoveryBackup().then(
      (got) => {
        if (!over) setBackup(got);
      },
      (thrown: unknown) => {
        if (!over) setFailed(thrown);
      },
    );
    return () => {
      over = true;
    };
  }, [node]);

  if (failed) return <Notice kind="error">{describeError(failed)}</Notice>;
  if (!backup) return <Loading error={null} />;

  if (checking) {
    const submit = (event: FormEvent) => {
      event.preventDefault();
      confirm.mutate(backup.checkPositions.map((_, index) => answers[index] ?? ""));
    };
    return (
      <div>
        <h1>Check your backup</h1>
        <p>Type these words from your printed or written copy, not from memory.</p>
        <form onSubmit={submit} className="form">
          {backup.checkPositions.map((position, index) => (
            <div key={position} className="inline-form">
              <label htmlFor={`word-${position}`}>Word {position}</label>
              <input
                id={`word-${position}`}
                autoComplete="off"
                spellCheck={false}
                value={answers[index] ?? ""}
                onChange={(event) => {
                  const next = [...answers];
                  next[index] = event.target.value;
                  setAnswers(next);
                }}
              />
            </div>
          ))}
          <div className="actions">
            <button type="button" onClick={() => setChecking(false)}>
              Show the words again
            </button>
            <button type="submit" className="primary" disabled={confirm.isPending}>
              Confirm backup
            </button>
          </div>
        </form>
        {confirm.error ? <Notice kind="error">{describeError(confirm.error)}</Notice> : null}
      </div>
    );
  }

  return (
    <div>
      <h1 className="no-print">Write down your backup words</h1>
      <div className="no-print">
        <Notice kind="warning">
          <strong>Losing or leaking your backup words ends this artist identity.</strong> If you
          lose them, nobody can restore it: not Supersonic, not anyone. If someone else gets
          them, they can take the identity over for good. There is no reset.
        </Notice>
        <p>
          Print this page or write the twelve words down, in order. Do not photograph them, and
          do not keep them in a file on this computer or in the cloud.
        </p>
      </div>
      <Sheet backup={backup} />
      <div className="no-print">
        <div className="actions">
          <button type="button" onClick={() => window.print()}>
            Print this page
          </button>
        </div>
        <label className="check">
          <input type="checkbox" checked={kept} onChange={(event) => setKept(event.target.checked)} />
          I have printed or written down my backup words and put them somewhere safe.
        </label>
        <div className="actions">
          <button type="button" className="primary" disabled={!kept} onClick={() => setChecking(true)}>
            Continue
          </button>
        </div>
        <p className="muted small">
          Nothing else in the app is available until the backup is confirmed.
        </p>
      </div>
    </div>
  );
}

export function Identity() {
  const identity = useIdentity();
  if (!identity.data) return <Loading error={identity.error} />;
  if (!identity.data.exists) return <Create />;
  if (!identity.data.backupConfirmed) return <Backup />;
  return (
    <div>
      <h1>Backup words</h1>
      <dl className="facts">
        <dt>Artist name</dt>
        <dd>{identity.data.name}</dd>
        <dt>Backup words</dt>
        <dd>Written down and checked</dd>
      </dl>
      <p>
        Your backup words are only on the paper you made: this app does not show them again.
        Keep that paper safe. It is the one way back if this computer is lost.
      </p>
      <details className="details">
        <summary>Details</summary>
        <dl className="facts">
          <dt>Identifier</dt>
          <dd>
            <code>{identity.data.artistId}</code>
          </dd>
        </dl>
        <p className="muted small">
          The key that signs your releases is on this computer and never leaves it. The backup
          words are the recovery key: they can replace the signing key if it is lost or stolen.
        </p>
      </details>
    </div>
  );
}
