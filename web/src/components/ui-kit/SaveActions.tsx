import { Show } from "solid-js";
import { Button } from "./Button";

export function SaveActions(props: {
  labels: { save: string; cancel: string; saving: string; saved: string; unsaved: string };
  label?: string;
  onCancel: () => void;
  disabled?: boolean;
  dirty: boolean;
  saving: boolean;
  saved: boolean;
}) {
  const success = () => props.saved && !props.dirty && !props.saving;
  const status = () => {
    if (props.saving) return props.labels.saving;
    if (props.dirty) return props.labels.unsaved;
    if (success()) return props.labels.saved;
    return "";
  };

  return <gw-save-actions class="gw-save-actions">
    <Button variant="primary" type="submit" aria-busy={props.saving ? "true" : undefined}
      disabled={props.disabled || props.saving}>{props.label ?? props.labels.save}</Button>
    <Show when={props.dirty}><Button type="button" disabled={props.saving} onClick={props.onCancel}>{props.labels.cancel}</Button></Show>
    <span class="gw-save-status" role="status" data-saved={success() ? "true" : undefined}>{status()}</span>
  </gw-save-actions>;
}
