import { randomId } from "../../helpers/randomId";
import { createSignal, For, onCleanup, Show } from "solid-js";
import { Button } from "../../components/ui-kit/Button";
import { InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import { companionPanel, transferCompanionInvitation } from "../../helpers/companion-panel";
import { usePanel } from "../../helpers/panel";
import { panelAddress, readSelection, type ConnectionProfile } from "../profiles/profiles";
import { settingsSectionPath } from "../settings/sections";

export interface RoomInvitation {
  invitation: { url: string; home: string; code: string };
  expires: number;
  certificate: string;
}

export function InvitationTransfer(props: { issued: RoomInvitation; place: string }) {
  const panel = usePanel();
  const t = () => panel.t().homeControl;
  const [profiles, setProfiles] = createSignal<ConnectionProfile[]>();
  const [status, setStatus] = createSignal<"waiting" | "sent">();
  let speakerTab: Window | null = null;
  const [error, setError] = createSignal("");
  const envelope = () => JSON.stringify({ ...props.issued, place: props.place });
  let receipt: HTMLElement | undefined;
  let stop: (() => void) | undefined;
  onCleanup(() => stop?.());

  function showReceipt() {
    setStatus("sent");
    requestAnimationFrame(() => receipt?.focus());
  }

  function choose() {
    setError("");
    setStatus(undefined);
    stop?.();
    try { setProfiles((companionPanel()?.profiles ?? readSelection().profiles).filter(profile => profile.mode === "speaker")); }
    catch { setError(panel.t().profiles.loadError); }
  }

  function transfer(profile: ConnectionProfile) {
    stop?.();
    setError(""); setStatus(undefined);
    const issued = props.issued;
    const remaining = issued.expires * 1000 - Date.now();
    if (remaining <= 0) { setError(panel.t().errors.home_server_invite); return; }
    if (companionPanel()) {
      setStatus("waiting");
      void transferCompanionInvitation(profile, issued).catch(() => {
        setStatus(undefined);
        setError(t().openSpeakerFailed);
      });
      return;
    }
    const destination = new URL(settingsSectionPath("home-server"), panelAddress(profile));
    const token = randomId();
    destination.hash = new URLSearchParams({ transfer: token, from: location.origin }).toString();
    const child = window.open(destination.href, "_blank");
    if (!child) { setError(t().openSpeakerFailed); return; }
    speakerTab = child;
    const receive = (event: MessageEvent) => {
      if (event.source !== child || event.origin !== destination.origin ||
          event.data?.ready !== token) return;
      if (issued !== props.issued || issued.expires * 1000 <= Date.now()) {
        stop?.(); setError(panel.t().errors.home_server_invite); return;
      }
      child.postMessage({ transfer: token, issued }, destination.origin);
      setProfiles(undefined);
      showReceipt();
      stop?.();
    };
    const timeout = window.setTimeout(() => { stop?.(); setStatus(undefined); setError(panel.t().errors.home_server_invite); }, remaining);
    stop = () => { window.removeEventListener("message", receive); clearTimeout(timeout); };
    window.addEventListener("message", receive);
    setStatus("waiting");
  }

  return <>
    <Show when={status() !== "sent"}><Button type="button" variant="primary" data-goodwin-transfer value={envelope()}
      ref={button => button.addEventListener("goodwin-invitation-sent", showReceipt)}
      onClick={choose}>{t().sendInvitation}</Button></Show>
    <Show when={profiles()}>{choices => <div class="gw-stack" role="group" aria-label={t().chooseSpeaker}>
      <For each={choices()} fallback={<p>{t().noSpeakerProfiles} <a href="/profiles">{panel.t().profiles.title}</a></p>}>{profile =>
        <Button type="button" onClick={() => transfer(profile)}>{profile.name} · {profile.address}</Button>
      }</For>
    </div>}</Show>
    <Show when={status()}><gw-surface tone="pending" class="gw-card" role="status" tabindex={-1} ref={element => { receipt = element; }}
      data-transfer-sent={status() === "sent" ? "" : undefined}>
      <StatusIndicator prominent tone="pending">{status() === "sent" ? t().invitationSent : t().waitForSpeaker}</StatusIndicator>
      <Show when={status() === "sent"}><p>{t().confirmOnSpeaker}</p></Show>
      <Show when={status() === "sent"}><Button type="button" data-goodwin-transfer value={envelope()} onClick={() => {
        if (speakerTab && !speakerTab.closed) speakerTab.focus();
        else choose();
      }}>{t().speakerPairing}</Button></Show>
    </gw-surface></Show>
    <Show when={status() === "sent"}><Button type="button" variant="quiet" onClick={() => setStatus(undefined)}>
      {t().invitationDetails}
    </Button></Show>
    <Show when={error()}><InlineError>{error()}</InlineError></Show>
  </>;
}
