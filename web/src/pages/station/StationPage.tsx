import { createSignal, For, Show } from "solid-js";
import { SpeakerIdentity } from "../../components/SpeakerIdentity";
import { Icon } from "../../components/icons";
import { PageHeader } from "../../components/PageHeader";
import { Button, ButtonLink } from "../../components/ui-kit/Button";
import { Switch } from "../../components/ui-kit/Switch";
import { InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import { panelLocation } from "../../helpers/companion-panel";
import { errorLabel } from "../../helpers/words";
import { usePanel } from "../../helpers/panel";
import { setupPath } from "../../helpers/readiness";
import styles from "./StationPage.module.css";

export function StationPage() {
  const panel = usePanel();
  const [voiceError, setVoiceError] = createSignal("");
  const showSetup = () => panel.assistantNeedsSetup() && !panel.setupDismissed();
  const destinations = () => [
    { href: "/settings", title: panel.t().speakerSettings, hint: panel.t().speakerSettingsHint },
    ...(panel.builtinProvider() ? [] : [{ href: setupPath, title: panel.t().firstRun.openWizard, hint: panel.t().firstRun.voiceNext }]),
    { href: "/settings/assistant", title: panel.t().assistant, hint: panel.t().assistantDescription },
  ];
  return <>
    <PageHeader title={panel.t().station} showMicrophone={false} showRequestStatus={false} context={{ href: "/", label: panel.deviceLabel(), profile: true }} />
    <div class={["gw-page", styles.page, styles.speakerPage]}>
      <Show when={panel.snapshot()} fallback={<p role="status">{panel.status()}</p>}>{state =>
        <gw-surface class={styles.summary}>
          <div class={styles.mobileIdentity}><SpeakerIdentity /></div>
          <div class={styles.desktopIdentity}>
            <h2>{panel.deviceLabel()}</h2>
            <dl>
              <div><dt>{panel.t().profiles.address}</dt><dd>{panelLocation().host}</dd></div>
              <Show when={state().wake_model}>{model => <div><dt>{panel.t().wakeWord}</dt><dd>{model().wake_word}</dd></div>}</Show>
            </dl>
          </div>
          <div class={styles.connection} role="status" data-offline={!panel.reachable() || undefined}>
            <StatusIndicator prominent tone={!panel.reachable() ? "error" : state().active ? "pending" : "success"}>
              {panel.reachable() ? panel.t().homeControl.online : panel.t().disconnected}
            </StatusIndicator>
            <Show when={panel.reachable()}><p>{panel.status()}</p></Show>
          </div>
          <div class={styles.microphone}><Switch label={panel.t().stationMicrophone} hint={state().settings.microphone_muted ? panel.t().microphoneOff : panel.t().microphoneOn} checked={!state().settings.microphone_muted}
            disabled={!panel.reachable() || panel.microphonePending() || !state().microphone}
            onChange={enabled => void panel.setMicrophoneMuted(!enabled)} /></div>
          <Show when={panel.microphoneError()}><InlineError>{errorLabel(panel.t(), panel.microphoneError())}</InlineError></Show>
          <Show when={!state().active && !showSetup()}>
            <Button type="button" variant="primary"
              disabled={panel.pending() || !panel.reachable() || !state().microphone || state().settings.microphone_muted
                || (state().voice_provider_ready ?? state().provider_ready) === false}
              onClick={() => { setVoiceError(""); void panel.testStation("manual", setVoiceError); }}>{panel.t().startVoiceRequest}</Button>
          </Show>
          <Show when={voiceError()}><InlineError>{errorLabel(panel.t(), voiceError())}</InlineError></Show>
          <Show when={showSetup()}><ButtonLink variant="primary" href={panel.builtinProvider() ? "/settings/assistant" : setupPath}>{panel.t().firstRun.resume}</ButtonLink></Show>
          <div class={styles.links}>
            <ButtonLink href="/chat">{panel.t().stationChat}<Icon name="chevronRight" size={16} /></ButtonLink>
            <ButtonLink class={styles.mobileSettings} href="/settings">{panel.t().speakerSettings}<Icon name="chevronRight" size={16} /></ButtonLink>
            <ButtonLink href="/voice">{panel.t().voicePage}<Icon name="chevronRight" size={16} /></ButtonLink>
          </div>
        </gw-surface>
      }</Show>
      <nav class={styles.destinations} aria-label={panel.t().speakerControls}>
        <h2>{panel.t().speakerControls}</h2>
        <For each={destinations()}>{section =>
          <a href={section.href}>
            <span><strong>{section.title}</strong><small>{section.hint}</small></span>
            <Icon name="chevronRight" size={16} />
          </a>
        }</For>
      </nav>
    </div>
  </>;
}
