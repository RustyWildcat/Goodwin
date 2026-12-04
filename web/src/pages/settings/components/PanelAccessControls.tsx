import { createSignal, Show } from "solid-js";
import { PanelPasswordForm } from "../../../components/PanelPasswordForm";
import { Button } from "../../../components/ui-kit/Button";
import { ConfirmDialog } from "../../../components/ui-kit/ConfirmDialog";
import { usePanel } from "../../../helpers/panel";
import { errorLabel } from "../../../helpers/words";

export function PanelAccessControls() {
  const panel = usePanel();
  const [creating, setCreating] = createSignal(false);
  const [changing, setChanging] = createSignal(false);
  const [confirming, setConfirming] = createSignal(false);
  const [disableError, setDisableError] = createSignal("");
  const pending = () => panel.pending() || !panel.reachable();

  function beginCreation() {
    panel.clearError();
    setCreating(true);
  }

  async function disablePassword() {
    setDisableError("");
    if (await panel.openAccess(setDisableError)) {
      panel.clearPasswordChange();
      setConfirming(false);
    }
  }

  return <Show when={panel.access()?.protected} fallback={<div class="gw-stack">
    <p>{panel.t().openAccess}</p>
    <Show when={creating()} fallback={
      <Button type="button" disabled={pending()} onClick={beginCreation}>{panel.t().enablePassword}</Button>
    }>
      <PanelPasswordForm mode="enable" onSuccess={() => { setCreating(false); }} />
      <Button type="button" disabled={pending()} onClick={() => setCreating(false)}>{panel.t().cancel}</Button>
    </Show>
  </div>}>
    <gw-surface tone="selected" class="gw-card"><gw-text kind="caption">{panel.t().panelAccess}</gw-text><p>{panel.t().passwordAccess}</p></gw-surface>
    <Show when={changing()} fallback={<Button type="button" variant="primary" disabled={pending()} onClick={() => {
      panel.clearError(); panel.clearPasswordChange(); setChanging(true);
    }}>{panel.t().changePassword}</Button>}>
      <p>{panel.t().passwordRotationHint}</p>
      <PanelPasswordForm mode="change" onSuccess={() => { setChanging(false); }} />
      <Button type="button" disabled={pending()} onClick={() => { panel.clearError(); setChanging(false); }}>{panel.t().cancel}</Button>
    </Show>
    <Show when={panel.passwordChanged()}><span role="status">{panel.t().saved}</span></Show>
    <Button type="button" disabled={pending()} onClick={() => { setDisableError(""); setConfirming(true); }}>
      {panel.t().disablePassword}
    </Button>
    <ConfirmDialog open={confirming()} title={panel.t().disablePassword} description={panel.t().openAccessDescription}
      cancel={panel.t().cancel} confirm={panel.t().disablePassword} busy={panel.pending()}
      error={disableError() ? errorLabel(panel.t(), disableError()) : undefined}
      onCancel={() => setConfirming(false)} onConfirm={() => void disablePassword()} />
  </Show>;
}
