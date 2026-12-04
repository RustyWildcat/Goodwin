import { createSignal, onSettled, Show } from "solid-js";
import { Button } from "../../../components/ui-kit/Button";
import { Disclosure } from "../../../components/ui-kit/Disclosure";
import { Field } from "../../../components/ui-kit/Field";
import { InlineError, StatusIndicator } from "../../../components/ui-kit/Feedback";
import { api, ApiError, type WifiStatus } from "../../../helpers/api";
import { panelLocation } from "../../../helpers/companion-panel";
import { protectDraft } from "../../../helpers/drafts";
import { usePanel } from "../../../helpers/panel";
import { errorLabel } from "../../../helpers/words";
import { settingsSectionPath } from "../sections";

export function WifiForm() {
  const panel = usePanel();
  const t = panel.t;
  const [status, setStatus] = createSignal<WifiStatus>();
  const [ssid, setSsid] = createSignal("");
  const [password, setPassword] = createSignal("");
  const [error, setError] = createSignal("");
  const [readError, setReadError] = createSignal("");
  const [sending, setSending] = createSignal(false);
  const switching = () => status()?.status === "connecting";
  const settled = () => {
    const value = status();
    return value && value.status !== "connecting" ? value : undefined;
  };
  const available = () => !!settled() && settled()?.configurable !== false;
  let version = 0;
  protectDraft(() => !switching() && Boolean(ssid() || password()), path => path.replace(/\/$/, "") === settingsSectionPath("network"));

  onSettled(() => {
    let live = true;
    let refreshing = false;
    const refresh = async () => {
      if (refreshing || sending()) return;
      refreshing = true;
      const requestVersion = version;
      try {
        const next = await api<WifiStatus>("network");
        if (!live || requestVersion !== version) return;
        setStatus(next);
        setReadError("");
      } catch (reason) {
        if (live && requestVersion === version && !switching()) {
          setReadError(reason instanceof ApiError ? reason.code : "internal");
        }
      } finally {
        refreshing = false;
      }
    };
    void refresh();
    const timer = window.setInterval(() => { void refresh(); }, 4000);
    return () => { live = false; window.clearInterval(timer); };
  });

  async function connect(event: SubmitEvent) {
    event.preventDefault();
    if (!ssid() || sending() || switching() || !available()) return;
    version++;
    setSending(true);
    setError("");
    try {
      await api("network", "PUT", { ssid: ssid(), password: password() });
      setStatus({ status: "connecting" });
      setPassword("");
      setSsid("");
    } catch (reason) {
      setError(reason instanceof ApiError ? reason.code : "internal");
    } finally {
      setSending(false);
    }
  }

  return <div class="gw-stack">
    <Show when={settled()}>{current => <>
      <StatusIndicator tone={current().status === "connected" ? "success" : "pending"}>
        {current().status === "connected" ? t().embedded.wifiConnected
          : current().status === "setup" ? t().embedded.wifiSetup : t().embedded.wifiDisconnected}
      </StatusIndicator>
      <Show when={current().ssid}><gw-surface class="gw-card"><gw-text kind="caption">{t().embedded.currentNetwork}</gw-text><gw-text>{current().ssid}</gw-text></gw-surface></Show>
      <Show when={current().address}><gw-surface class="gw-card"><gw-text kind="caption">{t().embedded.ipAddress}</gw-text><gw-text kind="code">{current().address}</gw-text></gw-surface></Show>
      <Show when={current().configurable === false}><p>{t().errors.wifi_read_only}</p></Show>
      <Show when={current().error}>{code => <InlineError>{errorLabel(t(), code())}</InlineError>}</Show>
    </>}</Show>
    <Show when={switching()}><p role="status">{t().embedded.wifiSwitching}</p></Show>
    <Show when={readError()}><InlineError>{errorLabel(t(), readError())}</InlineError></Show>
    <Show when={error()}><InlineError>{errorLabel(t(), error())}</InlineError></Show>
    <Show when={available()}><form class="gw-stack" onSubmit={event => void connect(event)}>
      <Field label={t().embedded.wifiName}>
        {control => <input {...control} required maxlength={32} spellcheck={false} value={ssid()}
          onInput={event => setSsid(event.currentTarget.value)} />}
      </Field>
      <Field label={t().embedded.wifiPassword} hint={t().embedded.wifiPasswordHint}>
        {control => <input {...control} type="password" autocomplete="new-password" maxlength={64} value={password()}
          onInput={event => setPassword(event.currentTarget.value)} />}
      </Field>
      <Button type="submit" variant="primary" disabled={!ssid() || sending() || !!readError() || panel.busy()}>
        {t().embedded.wifiConnect}
      </Button>
    </form></Show>
    <Show when={available() || switching()}>
      <Disclosure title={t().embedded.wifiAfterSwitch} open={switching() || undefined}><p>{t().embedded.wifiReopen(panelLocation().port || (panelLocation().protocol === "https:" ? "443" : "80"))}
        {" "}{panel.device()?.platform === "espidf" ? t().embedded.wifiRetrySetup : t().embedded.wifiRetry}</p></Disclosure>
    </Show>
  </div>;
}
