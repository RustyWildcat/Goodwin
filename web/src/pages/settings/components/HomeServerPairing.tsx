import { createMemo, createSignal, onSettled, Show } from "solid-js";
import { Button } from "../../../components/ui-kit/Button";
import { Field } from "../../../components/ui-kit/Field";
import { InlineError, StatusIndicator } from "../../../components/ui-kit/Feedback";
import { Disclosure } from "../../../components/ui-kit/Disclosure";
import { api, ApiError } from "../../../helpers/api";
import { takeCompanionInvitation } from "../../../helpers/companion-panel";
import { usePanel } from "../../../helpers/panel";
import { errorLabel } from "../../../helpers/words";
import { settingsSectionPath } from "../sections";

type Status = { state: "unpaired" | "connecting" | "online" | "offline" | "invalid" | "revoked"; url?: string };
type Invitation = { url: string; home: string; code: string };

function parseInvitation(value: string): Invitation | undefined {
  try {
    const { url, home, code } = JSON.parse(value);
    const endpoint = new URL(url);
    if (endpoint.protocol === "wss:" && endpoint.pathname === "/" && !endpoint.username && !endpoint.password &&
      !endpoint.search && !endpoint.hash && typeof home === "string" && /^[a-f0-9]{64}$/.test(home) &&
      typeof code === "string" && /^[a-f0-9]{64}$/.test(code)) return { url: endpoint.href, home, code };
  } catch { /* The owner may still be pasting the invitation. */ }
}

export function HomeServerPairing() {
  const panel = usePanel();
  const t = () => panel.t().homeControl;
  const [status, setStatus] = createSignal<Status>();
  const [unreachable, setUnreachable] = createSignal(false);
  const [raw, setRaw] = createSignal("");
  const [ca, setCa] = createSignal("");
  const [error, setError] = createSignal("");
  const [pending, setPending] = createSignal(false);
  const [received, setReceived] = createSignal(false);
  const invitation = createMemo(() => parseInvitation(raw()));

  onSettled(() => {
    const companion = takeCompanionInvitation();
    if (companion) {
      setRaw(JSON.stringify(companion.invitation)); setCa(companion.certificate); setReceived(true);
      return;
    }
    const sender = window.opener;
    const params = new URLSearchParams(location.hash.slice(1));
    const token = params.get("transfer");
    const origin = params.get("from");
    if (!sender || !token || !/^[a-f0-9]{32}$/.test(token) || !origin) return;
    try {
      const peer = new URL(origin);
      if (!["http:", "https:"].includes(peer.protocol) || peer.origin !== origin) return;
    } catch { return; }
    const receive = (event: MessageEvent) => {
      if (event.source !== sender || event.origin !== origin || event.data?.transfer !== token) return;
      const issued = event.data.issued;
      const body = JSON.stringify(issued?.invitation);
      if (!body || !parseInvitation(body) || typeof issued.certificate !== "string" ||
          !Number.isSafeInteger(issued.expires) || Date.now() >= issued.expires * 1000) return;
      setRaw(body); setCa(issued.certificate); setReceived(true);
      window.removeEventListener("message", receive);
      window.opener = null;
      history.replaceState(history.state, "", location.pathname + location.search);
    };
    window.addEventListener("message", receive);
    sender.postMessage({ ready: token }, origin);
    return () => window.removeEventListener("message", receive);
  });

  onSettled(() => {
    let live = true;
    let timer = 0;
    async function refresh() {
      try {
        const next = await api<Status>("home-server");
        if (live) { setUnreachable(false); setStatus(next); }
      } catch {
        if (live) setUnreachable(true);
      } finally {
        if (live) timer = window.setTimeout(refresh, 1500);
      }
    }
    void refresh();
    return () => { live = false; clearTimeout(timer); };
  });

  async function connect(event: SubmitEvent) {
    event.preventDefault();
    const target = invitation();
    if (!target || pending()) return;
    setError("");
    setPending(true);
    try {
      await api("home-server", "POST", { ...target, ca: ca().trim() }, 25_000);
      setStatus({ state: "connecting", url: target.url });
      setRaw("");
      setCa("");
    } catch (reason) {
      setError(reason instanceof ApiError ? reason.code : "internal");
    } finally { setPending(false); }
  }

  return <section class="gw-stack">
    <gw-surface class="gw-card" tone={unreachable() ? "error" : "subtle"}>
      <div role="status"><StatusIndicator tone={unreachable() ? "error" : status()?.state === "online" ? "success" : !status() || status()?.state === "connecting" ? "pending" : "neutral"}>
        {unreachable() ? panel.t().disconnected : status() ? t()[status()!.state] : panel.t().connecting}
      </StatusIndicator></div>
      <Show when={status()?.url}><gw-text kind="code">{status()?.url}</gw-text></Show>
    </gw-surface>
    <Show when={panel.access()?.protected} fallback={<a href={settingsSectionPath("panel")}>{panel.t().errors.home_server_password}</a>}>
      <Disclosure title={t().invitation} open={received() || undefined}>
      <form class="gw-stack" onSubmit={event => void connect(event)}>
        <Field label={t().invitation} error={raw() && !invitation() ? panel.t().errors.home_server_invite : undefined}>
          {attrs => <textarea {...attrs} name="invitation" rows={3} value={raw()} disabled={pending()}
            onInput={e => { setRaw(e.currentTarget.value); setError(""); }} />}
        </Field>
        <Show when={invitation()}>{target => <>
          <p>{t().trust} <strong>{target().url}</strong></p>
          <Field label={t().certificate} hint={t().certHint}>
            {attrs => <textarea {...attrs} name="certificate" rows={4} value={ca()} disabled={pending()}
              onInput={e => { setCa(e.currentTarget.value); setError(""); }} />}
          </Field>
          <Button type="submit" variant="primary" disabled={pending()}>{pending() ? t().connecting : t().confirm}</Button>
        </>}</Show>
        <Show when={error()}><InlineError>{errorLabel(panel.t(), error())}</InlineError></Show>
      </form>
      </Disclosure>
    </Show>
  </section>;
}
