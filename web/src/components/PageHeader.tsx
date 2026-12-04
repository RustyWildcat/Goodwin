import { createEffect, Show, type ParentProps } from "solid-js";
import { usePanel } from "../helpers/panel";
import { errorLabel } from "../helpers/words";
import { Button } from "./ui-kit/Button";
import { Icon } from "./icons";
import styles from "./PageHeader.module.css";

export function PageHeader(props: ParentProps<{ title: string; showRequestStatus?: boolean; showMicrophone?: boolean; showVoiceCancel?: boolean; context?: { href: string; label: string; profile?: boolean } }>) {
  const panel = usePanel();
  const muted = () => panel.snapshot()?.settings.microphone_muted === true;
  createEffect(() => props.title, title => { document.title = `${title} · Goodwin`; });

  return <header class={styles.header} data-goodwin-host-header data-context={props.context ? "" : undefined}>
    <a class={styles.hostBack} href="/profiles" data-host-action="back" aria-label={panel.t().hostBack}>
      <Icon name="arrowLeft" />
    </a>
    <Show when={props.context}>{context =>
      <a class={styles.context} href={context().href}>
        <Icon name="arrowLeft" size={18} /><span data-goodwin-profile-context={context().profile ? "" : undefined}>{context().label}</span>
      </a>
    }</Show>
    <h1 id="panel-page-title" tabindex={-1}>{props.title}</h1>
    <a class={styles.hostProfile} href="/profiles" data-host-action="profile" aria-label={panel.t().hostProfile}>
      <span class={styles.hostName}>{panel.server() ? panel.t().homeServer : panel.deviceLabel()}</span>
      <Icon name="more" />
    </a>
    <Show when={!panel.server()}>
    <span class={styles.status} role="status" data-paused={String(!panel.wakeReady())}
      data-local-status={props.showRequestStatus === false && panel.reachable() ? "" : undefined}>
      <gw-indicator aria-hidden="true" tone={!panel.reachable() ? "error" : panel.wakeReady() ? "active" : "pending"} /><span>{panel.status()}</span>
    </span>
    <div class={styles.actions}>
      {props.children}
      <Show when={props.showVoiceCancel !== false}><VoiceCancelAction /></Show>
      <Show when={props.showMicrophone !== false}><div class={styles.microphoneControl}>
        <Button type="button" class={styles.microphone} aria-label={panel.t().muteMicrophone}
          aria-pressed={muted() ? "true" : "false"} title={muted() ? panel.t().unmuteMicrophone : panel.t().muteMicrophone}
          disabled={!panel.snapshot() || !panel.reachable() || panel.microphonePending()}
          onClick={() => void panel.setMicrophoneMuted(!muted())}>
          <Icon name={muted() ? "micOff" : "mic"} size={19} />
        </Button>
        <Show when={panel.microphoneError()}>
          <p class={styles.microphoneError} role="alert">{errorLabel(panel.t(), panel.microphoneError())}</p>
        </Show>
      </div></Show>
    </div>
    </Show>
  </header>;
}

export function VoiceCancelAction(props: { inPage?: boolean }) {
  const panel = usePanel();
  return <Show when={panel.snapshot()?.active?.request_id}>{id =>
    <div class={props.inPage ? undefined : styles.microphoneControl}>
      <Button type="button" variant={props.inPage ? "primary" : "secondary"} disabled={!panel.reachable() || panel.voiceCancelPending()}
        onClick={() => void panel.cancelVoice(id())} aria-label={panel.t().cancelVoice}>{props.inPage ? panel.t().stopVoice : panel.t().cancelVoice}</Button>
      <Show when={panel.voiceCancelError()}>
        <p class={props.inPage ? "gw-inline-error" : styles.microphoneError} role="alert">{errorLabel(panel.t(), panel.voiceCancelError())}</p>
      </Show>
    </div>
  }</Show>;
}
