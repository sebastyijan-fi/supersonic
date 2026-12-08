// Small shared pieces. Anything with behaviour (sliders, switches,
// dialogs, progress) comes from Radix; these only dress them.
import type { Problem } from "@supersonic/client-core";
import { Progress } from "radix-ui";
import type { ReactNode } from "react";

export function Artwork(props: { src: string | null; size: number; title: string }) {
  const style = { width: props.size, height: props.size };
  return props.src ? (
    <img className="artwork" src={props.src} alt={`Cover of ${props.title}`} style={style} />
  ) : (
    <div className="artwork artwork-none" aria-hidden="true" style={style} />
  );
}

export function Bar(props: { value: number; max: number; label: string }) {
  const percent = props.max > 0 ? Math.min(100, (100 * props.value) / props.max) : 0;
  return (
    <Progress.Root className="bar" value={percent} max={100} aria-label={props.label}>
      <Progress.Indicator className="bar-fill" style={{ width: `${percent}%` }} />
    </Progress.Root>
  );
}

export function Problems(props: { problems: Problem[] }) {
  if (props.problems.length === 0) return null;
  return (
    <ul className="problems">
      {props.problems.map((problem, index) => (
        <li key={index} className={problem.severity} role={problem.severity === "error" ? "alert" : "note"}>
          {problem.message}
        </li>
      ))}
    </ul>
  );
}

export function Notice(props: { kind: "error" | "warning" | "ok"; children: ReactNode }) {
  return (
    <p className={`notice ${props.kind}`} role={props.kind === "error" ? "alert" : "status"}>
      {props.children}
    </p>
  );
}

export function Loading(props: { error: unknown }) {
  return props.error ? (
    <Notice kind="error">The node did not answer.</Notice>
  ) : (
    <p className="muted">Loading…</p>
  );
}
