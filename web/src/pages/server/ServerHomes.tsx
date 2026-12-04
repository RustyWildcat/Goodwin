import { createEffect, createSignal, For, onSettled, Show } from "solid-js";
import { PageHeader } from "../../components/PageHeader";
import { Button } from "../../components/ui-kit/Button";
import { Field } from "../../components/ui-kit/Field";
import { ConfirmDialog } from "../../components/ui-kit/ConfirmDialog";
import { InlineError } from "../../components/ui-kit/Feedback";
import { api, ApiError } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { errorLabel } from "../../helpers/words";
import { HomeChat } from "./HomeChat";
import styles from "./ServerHomes.module.css";
import TimersPage from "../../../../plugins/timers/ui";
import "../../../../plugins/timers/ui/style.css";

interface Named { id: string; name: string }
interface Device extends Named {
  roomId: string; revoked: boolean; inventoryLive: boolean;
  lastInventory?: { plugins: { id: string; version: string; state: "ready" | "disabled" | "unavailable" }[] };
}
interface Details { rooms: Named[]; devices: Device[]; assistantConfigured: boolean }

function HomeTimers(props: { home: string; details?: Details }) {
  const panel = usePanel();
  const t = () => panel.t().homeControl;
  const [selected, setSelected] = createSignal("");
  const [room, setRoom] = createSignal("");
  const speakers = () => props.details?.devices.filter(device => !device.revoked) ?? [];
  const origin = () => speakers().find(device => device.id === selected())?.id ?? speakers()[0]?.id;
  let pending: { payload: string; operation: string } | undefined;
  async function request<T>(path: string, method?: string, body?: unknown) {
    const route = `homes/${props.home}${path}`;
    if (method !== "POST") return api<T>(route, method, body);
    const fields = { ...(body as { seconds: number; name: string }), origin: origin(), room: room() || null };
    const payload = JSON.stringify(fields);
    if (pending?.payload !== payload) pending = { payload, operation: crypto.randomUUID() };
    const result = await api<T>(route, method, { ...fields, operation: pending.operation });
    pending = undefined;
    return result;
  }
  return <section><h2>{t().timers}</h2>
    <Field label={t().origin}>{attrs => <select {...attrs} value={origin() ?? ""} onChange={e => setSelected(e.currentTarget.value)}>
      <For each={speakers()}>{device => <option value={device.id} selected={device.id === origin()}>{device.name}</option>}</For>
    </select>}</Field>
    <Field label={t().destination}>{attrs => <select {...attrs} value={room()} onChange={e => setRoom(e.currentTarget.value)}>
      <option value="">{t().follow}</option>
      <For each={props.details?.rooms}>{item => <option value={item.id} selected={item.id === room()}>{item.name}</option>}</For>
    </select>}</Field>
    <TimersPage language={panel.language()} request={request} disableCreate={!origin()}
      deliveryLabel={status => t().delivery[status as keyof ReturnType<typeof t>["delivery"]] ?? status} />
  </section>;
}
interface Invite { invitation: { url: string; home: string; code: string }; expires: number; certificate: string }

function NameForm(props: { label: string; action: string; disabled: boolean; save: (name: string) => Promise<boolean> }) {
  const [name, setName] = createSignal("");
  return <form class={styles.form} onSubmit={async e => {
    e.preventDefault();
    if (await props.save(name().trim())) setName("");
  }}>
    <Field label={props.label}>{attrs => <input {...attrs} required maxlength={128} value={name()} disabled={props.disabled}
      onInput={e => setName(e.currentTarget.value)} />}</Field>
    <Button type="submit" disabled={props.disabled || !name().trim()}>{props.action}</Button>
  </form>;
}

export function ServerHomes() {
  const panel = usePanel();
  const t = () => panel.t().homeControl;
  const [homes, setHomes] = createSignal<Named[]>([]);
  const [home, setHome] = createSignal("");
  const [details, setDetails] = createSignal<Details>();
  const [room, setRoom] = createSignal("");
  const [issued, setIssued] = createSignal<Invite>();
  const [revoking, setRevoking] = createSignal<Device>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [readError, setReadError] = createSignal("");
  const route = () => `homes/${home()}`;
  let request = 0;
  const code = (reason: unknown) => reason instanceof ApiError ? reason.code : "internal";
  async function loadHomes() {
    const list = await api<Named[]>("homes");
    setHomes(list);
    if (!list.some(item => item.id === home())) setHome(list[0]?.id ?? "");
  }
  async function loadDetails(id: string) {
    const serial = ++request;
    try {
      const data = await api<Details>(`homes/${id}`);
      if (id !== home() || serial !== request) return;
      setDetails(data);
      if (!data.rooms.some(item => item.id === room())) setRoom(data.rooms[0]?.id ?? "");
      setReadError("");
    } catch (reason) { if (serial === request) setReadError(code(reason)); }
  }
  createEffect(home, id => {
    setDetails(undefined); setRoom(""); setIssued(undefined); setRevoking(undefined); setReadError("");
    if (!id) return;
    let live = true;
    let timer = 0;
    async function refresh() {
      await loadDetails(id);
      if (live) timer = window.setTimeout(refresh, 1500);
    }
    void refresh();
    return () => { live = false; request++; clearTimeout(timer); };
  });
  createEffect(room, () => { setIssued(undefined); setRevoking(undefined); });
  onSettled(() => { void loadHomes().catch(reason => setError(code(reason))); });
  async function action(run: () => Promise<void>) {
    if (busy()) return false;
    setBusy(true); setError("");
    try { await run(); return true; }
    catch (reason) { setError(code(reason)); return false; }
    finally { setBusy(false); }
  }
  const devices = () => details()?.devices.filter(d => d.roomId === room()) ?? [];
  return <><PageHeader title={t().homes} /><div class="gw-page">
    <div class={styles.directory}>
      <section>
        <Show when={homes().length}>
          <Field label={t().home}>{attrs => <select {...attrs} value={home()} disabled={busy()} onChange={e => setHome(e.currentTarget.value)}>
            <For each={homes()}>{item => <option value={item.id} selected={item.id === home()}>{item.name}</option>}</For>
          </select>}</Field>
        </Show>
        <NameForm label={t().newHome} action={t().addHome} disabled={busy()} save={name => action(async () => {
          const created = await api<Named>("homes", "POST", { name }); await loadHomes(); setHome(created.id);
        })} />
      </section>
      <Show when={home()}>
        <section>
          <Show when={details()?.rooms.length}>
            <Field label={t().room}>{attrs => <select {...attrs} value={room()} disabled={busy()} onChange={e => setRoom(e.currentTarget.value)}>
              <For each={details()?.rooms}>{item => <option value={item.id} selected={item.id === room()}>{item.name}</option>}</For>
            </select>}</Field>
          </Show>
          <NameForm label={t().newRoom} action={t().addRoom} disabled={busy()} save={name => action(async () => {
            const created = await api<Named>(route() + "/rooms", "POST", { name }); await loadDetails(home()); setRoom(created.id);
          })} />
        </section>
      </Show>
      <Show when={room()}>
        <section>
          <NameForm label={t().speaker} action={t().create} disabled={busy()} save={name => action(async () => {
            setIssued(await api<Invite>(route() + "/invitations", "POST", { room: room(), name }));
          })} />
          <Show when={issued()}>{result => <>
            <Field label={t().invitation} hint={t().inviteHint}>{attrs =>
              <textarea {...attrs} rows={3} readonly value={JSON.stringify(result().invitation)} onFocus={e => e.currentTarget.select()} />}</Field>
            <details><summary>{t().serverCertificate}</summary>
              <Field label={t().certificate}>{attrs => <textarea {...attrs} readonly rows={5}
                value={result().certificate} onFocus={e => e.currentTarget.select()} />}</Field>
            </details>
            <p>{t().expires} <time datetime={new Date(result().expires * 1000).toISOString()}>{new Date(result().expires * 1000).toLocaleTimeString(panel.language())}</time></p>
          </>}</Show>
        </section>
        <section><h2>{t().devices}</h2>
          <For each={devices()} keyed={d => d.id} fallback={<p>{t().noDevices}</p>}>{device =>
            <article><h3>{device().name}</h3>
              <p>{device().revoked ? t().revoked : device().inventoryLive ? t().online : t().offline}</p>
              <Show when={device().lastInventory}>{snapshot => <>
                <h4>{t().plugins}</h4>
                <For each={snapshot().plugins} fallback={<p>{t().noPlugins}</p>}>{pkg => <p>{pkg.id} · {pkg.version} · {t().packageState[pkg.state]}</p>}</For>
              </>}</Show>
              <Show when={!device().revoked}><Button disabled={busy()} onClick={() => setRevoking(device())}>{t().revoke}</Button></Show>
            </article>
          }</For>
        </section>
      </Show>
      <For each={details()?.assistantConfigured ? [home()] : []}>{id => <HomeChat home={id} />}</For>
      <For each={home() ? [home()] : []}>{id => <HomeTimers home={id} details={details()} />}</For>
      <Show when={error() || readError()}><InlineError>{errorLabel(panel.t(), error() || readError())}</InlineError></Show>
      <ConfirmDialog open={!!revoking()} title={t().revoke} description={revoking()?.name + " · " + t().revokeHint}
        cancel={panel.t().cancel} confirm={t().revoke} busy={busy()} onCancel={() => setRevoking(undefined)}
        onConfirm={() => void action(async () => {
          await api(route() + "/devices/" + revoking()!.id + "/revoke", "POST", {});
          setRevoking(undefined); await loadDetails(home());
        })} />
    </div>
  </div></>;
}
