import { createSignal, onSettled, Show } from "solid-js";
import { Button } from "../../../components/ui-kit/Button";
import { ConfirmDialog } from "../../../components/ui-kit/ConfirmDialog";
import { InlineError, StatusIndicator } from "../../../components/ui-kit/Feedback";
import { ApiError, api, type Access } from "../../../helpers/api";
import { usePanel } from "../../../helpers/panel";
import { settingsSectionPath } from "../sections";
import { errorLabel } from "../../../helpers/words";

interface Firmware {
  version: string;
  max_image_bytes: number;
  running_slot: string;
  verified: boolean;
}

export function FirmwareUpdate() {
  const panel = usePanel();
  const t = panel.t;
  const [info, setInfo] = createSignal<Firmware>();
  const [file, setFile] = createSignal<File>();
  let picker!: HTMLInputElement;
  const [error, setError] = createSignal("");
  const [confirm, setConfirm] = createSignal(false);
  const [installing, setInstalling] = createSignal(false);
  const [restarting, setRestarting] = createSignal(false);
  const disabled = () => !info() || !file() || installing() || restarting() || panel.busy();

  onSettled(() => {
    let live = true;
    let timer = 0;
    void api<Firmware>("firmware").then(value => { if (live) setInfo(value); })
      .catch(reason => { if (live) setError(reason instanceof ApiError ? reason.code : "internal"); });
    const waitForRestart = async () => {
      if (!restarting()) return;
      const access = await api<Access>("access", "GET", undefined, 3_000).catch(() => undefined);
      if (!live || !access) return;
      if (!access.authorized) { window.location.reload(); return; }
      const current = await api<Firmware>("firmware", "GET", undefined, 3_000).catch(() => undefined);
      if (live && current?.verified && current.running_slot !== info()?.running_slot) {
        setInfo(current); setFile(undefined); setRestarting(false);
      }
    };
    timer = window.setInterval(() => void waitForRestart(), 4_000);
    return () => { live = false; window.clearInterval(timer); };
  });

  async function install() {
    setConfirm(false);
    const image = file();
    if (!image || disabled()) return;
    setInstalling(true);
    setError("");
    try {
      await api("firmware", "POST", new Blob([image], { type: "application/octet-stream" }), 180_000);
      setRestarting(true);
    } catch (reason) {
      setError(reason instanceof ApiError ? reason.code : "firmware_update_failed");
    } finally {
      setInstalling(false);
    }
  }

  return <div class="gw-stack">
    <Show when={info()}>{current => <gw-surface class="gw-card"><gw-text kind="caption">{t().coreUpdateInstalled}</gw-text>
      <p><gw-text kind="code">{current().version}</gw-text></p>
      <Show when={current().verified}><StatusIndicator tone="success">{t().embedded.verifiedFirmware}</StatusIndicator></Show>
    </gw-surface>}</Show>
    <gw-surface class="gw-card"><gw-status role="status" tone={file() ? "success" : "neutral"}>
      {file()?.name ?? t().embedded.noFirmware}</gw-status>
      <p>{t().embedded.firmwareHint}</p></gw-surface>
    <Button type="button" variant={file() ? "secondary" : "primary"} disabled={(info()?.max_image_bytes ?? 0) < 4096 || installing() || restarting()}
      onClick={() => picker.click()}>{t().embedded.chooseFirmware}</Button>
    <input ref={picker} type="file" hidden aria-label={t().embedded.firmwareImage} accept=".bin,application/octet-stream"
        disabled={installing() || restarting()} onChange={event => {
          const selected = event.currentTarget.files?.[0];
          const fits = selected && selected.size >= 4096 && selected.size <= (info()?.max_image_bytes ?? 0);
          setFile(fits ? selected : undefined);
          setError(selected && !fits ? "invalid_firmware" : "");
        }} />
    <Show when={file()}><Button type="button" variant="primary" disabled={disabled()} onClick={() => setConfirm(true)}>
      {t().coreUpdateConfirm}
    </Button></Show>
    <Show when={installing() || restarting()}><StatusIndicator tone="pending">
      {restarting() ? t().coreUpdateRestart : t().embedded.firmwareInstalling}
    </StatusIndicator></Show>
    <Show when={error()}><InlineError>{errorLabel(t(), error())}</InlineError></Show>
    <Show when={error() === "core_update_password_required"}><a class="gw-button" href={settingsSectionPath("panel")}>{t().panelAccess}</a></Show>
    <ConfirmDialog open={confirm()} title={t().coreUpdateConfirm} description={t().coreUpdateRestart}
      cancel={t().cancel} confirm={t().coreUpdateConfirm} onCancel={() => setConfirm(false)}
      onConfirm={() => void install()} />
  </div>;
}
