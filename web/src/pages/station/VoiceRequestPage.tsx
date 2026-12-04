import { createSignal, Show } from "solid-js";
import { PageHeader, VoiceCancelAction } from "../../components/PageHeader";
import { Button, ButtonLink } from "../../components/ui-kit/Button";
import { InlineError } from "../../components/ui-kit/Feedback";
import { usePanel } from "../../helpers/panel";
import { errorLabel } from "../../helpers/words";
import { RequestDetails } from "../settings/components/VoiceCheck";
import { Icon } from "../../components/icons";
import { Disclosure } from "../../components/ui-kit/Disclosure";
import styles from "./StationPage.module.css";

export function VoiceRequestPage() {
  const panel = usePanel();
  const [error, setError] = createSignal("");
  const blocked = () => {
    const state = panel.snapshot();
    if (!panel.reachable()) return panel.t().disconnected;
    if (!state) return panel.t().connecting;
    if (state.active) return state.active.source === "chat" ? panel.t().errors.busy : panel.t().stages[state.active.stage];
    if (!state.microphone) return panel.t().errors.microphone;
    if (state.settings.microphone_muted) return panel.t().microphoneMuted;
    if ((state.voice_provider_ready ?? state.provider_ready) === false || panel.assistantNeedsSetup()) return panel.t().voiceSetupHint;
    return "";
  };
  const active = () => panel.snapshot()?.active;
  const voiceActive = () => active()?.source !== "chat" ? active() : undefined;
  const last = () => panel.snapshot()?.last_voice;
  const lastError = () => !active() && last()?.error;
  const statusTone = () => {
    if (active()) return voiceActive()?.stage === "recording" || voiceActive()?.stage === "playing" ? "selected" : "pending";
    if (lastError() === "cancelled" || panel.snapshot()?.settings.microphone_muted) return "subtle";
    return blocked() || lastError() ? "error" : "selected";
  };
  return <>
    <PageHeader title={panel.t().voicePage} showRequestStatus={false} showMicrophone={false} showVoiceCancel={false}
      context={{href: panel.builtinProvider() ? "/" : "/station", label: panel.deviceLabel(), profile: true}} />
    <div class={["gw-page", styles.voicePage]}>
      <Show when={!active() && !blocked() && !lastError() ? last() : undefined}>{report => <>
        <Show when={report().transcript}>{text => <gw-message from="user"><span slot="author">{panel.t().voiceAuthor}</span><p>{text()}</p></gw-message>}</Show>
        <Show when={report().answer}>{text => <gw-message from="assistant"><span slot="author">Goodwin</span><p>{text()}</p></gw-message>}</Show>
      </>}</Show>
      <Show when={active() || blocked() || lastError() || !(last()?.transcript || last()?.answer)}>
        <gw-surface tone={statusTone()} class={styles.voiceStatus} role="status">
          <gw-text kind="caption">{panel.t().stationMicrophone}</gw-text>
          <gw-text kind="section">{blocked() || (lastError() ? errorLabel(panel.t(), lastError() || "") : panel.t().voiceReady)}</gw-text>
        </gw-surface>
      </Show>
      <Show when={voiceActive()?.stage === "recording" || voiceActive()?.stage === "playing"}>
        <gw-surface tone="selected" class={styles.voiceWave}>
          <gw-amplitude aria-hidden="true" />
          <gw-text kind="caption">{active()?.stage === "recording" ? panel.t().firstRun.speakNow : panel.t().stages.playing}</gw-text>
        </gw-surface>
      </Show>
      <Show when={voiceActive()?.request_id} fallback={
        <Button type="button" variant="primary" disabled={panel.pending() || !!blocked()} onClick={() => {
          setError(""); void panel.testStation("manual", setError);
        }}>{lastError() && lastError() !== "cancelled" ? panel.t().plugins.retry : panel.t().startVoiceRequest}</Button>
      }><VoiceCancelAction inPage /></Show>
      <Show when={panel.snapshot()?.settings.microphone_muted}><Button type="button"
        disabled={!panel.reachable() || panel.microphonePending()} onClick={() => void panel.setMicrophoneMuted(false)}>
        {panel.t().unmuteMicrophone}
      </Button></Show>
      <Show when={panel.assistantNeedsSetup() || (panel.snapshot()?.voice_provider_ready ?? panel.snapshot()?.provider_ready) === false}>
        <ButtonLink href="/settings/assistant">{panel.t().assistant}<Icon name="chevronRight" size={16} /></ButtonLink>
      </Show>
      <Show when={error() || panel.microphoneError()}><InlineError>{errorLabel(panel.t(), error() || panel.microphoneError())}</InlineError></Show>
      <Show when={lastError() && lastError() !== "cancelled"}>
        <ButtonLink href="/settings/diagnostics">{panel.t().diagnostics}<Icon name="chevronRight" size={16} /></ButtonLink>
      </Show>
      <ButtonLink href="/chat">{panel.t().voiceChatHistory}<Icon name="chevronRight" size={16} /></ButtonLink>
      <Show when={last()}>{report =>
        <Disclosure title={panel.t().lastVoiceRequest}><RequestDetails t={panel.t()} language={panel.language()} report={report()} /></Disclosure>
      }</Show>
    </div>
  </>;
}
