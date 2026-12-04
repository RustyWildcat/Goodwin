import type { ParentProps } from "solid-js";

export function StatusIndicator(props: ParentProps<{ tone: "neutral" | "pending" | "success" | "error"; prominent?: boolean }>) {
  return <gw-status class="gw-status" data-tone={props.tone} tone={props.tone} data-prominent={props.prominent ? "" : undefined}>{props.children}</gw-status>;
}

export function InlineError(props: ParentProps<{ announce?: boolean }>) {
  return <gw-inline-error class="gw-inline-error" role={props.announce === false ? undefined : "alert"}>{props.children}</gw-inline-error>;
}

export function EmptyState(props: ParentProps) {
  return <gw-empty-state class="gw-empty-state">{props.children}</gw-empty-state>;
}
