import { randomId } from "../../helpers/randomId";
import { useSearchParams } from "@solidjs/router";
import { createEffect, createMemo, createSignal, For, onCleanup, onSettled, Show } from "solid-js";
import { PageHeader } from "../../components/PageHeader";
import { SpeakerIdentity } from "../../components/SpeakerIdentity";
import { Disclosure } from "../../components/ui-kit/Disclosure";
import { Button } from "../../components/ui-kit/Button";
import { Field } from "../../components/ui-kit/Field";
import { ConfirmDialog } from "../../components/ui-kit/ConfirmDialog";
import { EmptyState, InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import { api, ApiError } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { errorLabel } from "../../helpers/words";
import { HomeChat } from "./HomeChat";
import { InvitationTransfer, type RoomInvitation } from "./InvitationTransfer";
import styles from "./ServerHomes.module.css";
import TimersPage from "../../../../plugins/timers/ui";
import "../../../../plugins/timers/ui/style.css";

interface Named { id: string; name: string }
interface Device extends Named {
  roomId: string; revoked: boolean; inventoryLive: boolean;
  lastInventory?: { plugins: { id: string; version: string; state: "ready" | "disabled" | "unavailable" }[] };
}
interface Details { rooms: Named[]; devices: Device[]; assistantConfigured: boolean }

function HomeTimers(props: { home: string; details?: Details; roomId?: string; speakerId?: string }) {
  const panel = usePanel();
  const t = () => panel.t().homeControl;
  const [selected, setSelected] = createSignal(() => props.speakerId ?? "");
  const [room, setRoom] = createSignal(() => props.roomId ?? "");
  createEffect(() => props.roomId, id => { setRoom(id ?? ""); });
  createEffect(() => props.speakerId, id => { setSelected(id ?? ""); });
  const speakers = () => props.details?.devices.filter(device => !device.revoked) ?? [];
  const origin = () => selected() ? speakers().find(device => device.id === selected())?.id : speakers()[0]?.id;
  const validRoom = () => !room() || props.details?.rooms.some(item => item.id === room());
  let pending: { payload: string; operation: string } | undefined;
  async function request<T>(path: string, method?: string, body?: unknown) {
    const route = `homes/${props.home}${path}`;
    if (method !== "POST") return api<T>(route, method, body);
    const fields = { ...(body as { seconds: number; name: string }), origin: origin(), room: room() || null };
    const payload = JSON.stringify(fields);
    if (pending?.payload !== payload) pending = { payload, operation: randomId() };
    const result = await api<T>(route, method, { ...fields, operation: pending.operation });
    pending = undefined;
    return result;
  }
  return <section aria-label={t().timers} class={styles.timers}>
    <TimersPage language={panel.language()} request={request} canRetryCreation disableCreate={!origin() || !validRoom()}
      deliveryLabel={status => t().delivery[status as keyof ReturnType<typeof t>["delivery"]] ?? status}>
      <div class={styles.timerRouting}>
        <Field label={t().origin}>{attrs => <select {...attrs} value={origin() ?? ""} onChange={e => setSelected(e.currentTarget.value)}>
          <Show when={!origin()}><option value="">{t().chooseSpeaker}</option></Show>
          <For each={speakers()}>{device => <option value={device.id} selected={device.id === origin()}>{device.name}</option>}</For>
        </select>}</Field>
        <Field label={t().destination}>{attrs => <select {...attrs} value={room()} onChange={e => setRoom(e.currentTarget.value)}>
          <Show when={!validRoom()}><option value={room()} disabled>{t().missingRoom}</option></Show>
          <option value="">{t().follow}</option>
          <For each={props.details?.rooms}>{item => <option value={item.id} selected={item.id === room()}>{item.name}</option>}</For>
        </select>}</Field>
      </div>
    </TimersPage>
  </section>;
}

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

function CopyField(props: { label: string; hint?: string; value: string; rows: number }) {
  const panel = usePanel();
  const t = () => panel.t().homeControl;
  const [feedback, setFeedback] = createSignal<"copied" | "selected">();
  let input!: HTMLTextAreaElement;
  async function copy() {
    try {
      await navigator.clipboard.writeText(props.value);
      setFeedback("copied");
    } catch {
      input.focus();
      input.select();
      setFeedback("selected");
    }
  }
  createEffect(() => props.value, () => setFeedback(undefined));
  return <div class="gw-stack">
    <Field label={props.label} hint={props.hint}>{attrs => <textarea {...attrs} ref={input} readonly rows={props.rows}
      value={props.value} onFocus={e => e.currentTarget.select()} />}</Field>
    <Button type="button" aria-label={t().copy + " · " + props.label} onClick={() => void copy()}>{t().copy}</Button>
    <Show when={feedback()}>{value => <span role="status">{t()[value()]}</span>}</Show>
  </div>;
}

export function ServerHomes() {
  const panel = usePanel();
  const t = () => panel.t().homeControl;
  const desktop = window.matchMedia("(min-width: 600px)");
  const [wide, setWide] = createSignal(desktop.matches);
  const resized = () => setWide(desktop.matches);
  desktop.addEventListener("change", resized);
  onCleanup(() => desktop.removeEventListener("change", resized));
  const [homes, setHomes] = createSignal<Named[]>([]);
  const [homesLoaded, setHomesLoaded] = createSignal(false);
  const [search, setSearch] = useSearchParams();
  const home = createMemo(() => search.home
    ? homes().find(item => item.id === search.home)?.id ?? ""
    : homes()[0]?.id ?? "");
  const setHome = (id: string) => setSearch({ home: id, room: undefined, speaker: undefined, view: undefined });
  const view = () => ["chat", "timers", "room", "invite"].includes(String(search.view)) ? String(search.view) : "home";
  const homeName = () => homes().find(item => item.id === home())?.name ?? "";
  function href(tab?: string, roomId?: string, speakerId?: string) {
    const params = new URLSearchParams({ home: home() });
    if (tab) params.set("view", tab);
    if (roomId) params.set("room", roomId);
    if (speakerId) params.set("speaker", speakerId);
    return "/?" + params;
  }
  const [details, setDetails] = createSignal<Details>();
  const room = () => details()?.rooms.find(item => item.id === search.room);
  const selectedRoom = () => search.room ? room() : details()?.rooms[0];
  const visibleRoom = () => wide() && view() === "home" ? selectedRoom() : room();
  const roomView = () => view() === "room" || view() === "invite";
  const [issued, setIssued] = createSignal<RoomInvitation>();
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
    setHomesLoaded(true);
  }
  async function loadDetails(id: string) {
    const serial = ++request;
    try {
      const data = await api<Details>(`homes/${id}`);
      if (id !== home() || serial !== request) return;
      setDetails(data);
      setReadError("");
    } catch (reason) { if (serial === request) setReadError(code(reason)); }
  }
  createEffect(home, id => {
    setDetails(undefined); setIssued(undefined); setRevoking(undefined); setReadError("");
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
  createEffect(() => [home(), search.room, view()], () => { setIssued(undefined); setRevoking(undefined); setError(""); });
  onSettled(() => { void loadHomes().catch(reason => setError(code(reason))); });
  async function action(run: () => Promise<void>) {
    if (busy()) return false;
    setBusy(true); setError("");
    try { await run(); return true; }
    catch (reason) { setError(code(reason)); return false; }
    finally { setBusy(false); }
  }
  const devices = () => details()?.devices.filter(d => d.roomId === visibleRoom()?.id) ?? [];
  function createRoom(name: string) {
    return action(async () => {
      const source = home();
      const created = await api<Named>(route() + "/rooms", "POST", { name });
      if (source !== home()) return;
      await loadDetails(source);
      if (source === home()) setSearch({ home: source, room: created.id, speaker: undefined, view: "room" });
    });
  }
  function createHome(name: string) {
    return action(async () => {
      const created = await api<Named>("homes", "POST", { name });
      await loadHomes();
      setHome(created.id);
    });
  }
  const title = () => {
    switch (view()) {
      case "chat": return t().homeChat;
      case "timers": return t().timers;
      case "room": return t().roomSpeakers;
      case "invite": return t().inviteSpeaker;
      default: return t().homes;
    }
  };
  return <><PageHeader title={wide() ? t().homesAndRooms : title()} context={view() !== "home" && home() ? {
    href: (view() === "invite" || view() === "timers") && room() ? href("room", room()!.id) : href(),
    label: (view() === "invite" || view() === "timers") && room() ? room()!.name : homeName()
  } : undefined} /><div class={["gw-page", styles.serverPage]}>
    <div class={styles.directory}>
      <Show when={!error() && !readError() && (!homesLoaded() || (home() && !details()))}>
        <StatusIndicator tone="pending">{t().loadingHome}</StatusIndicator>
      </Show>
      <Show when={homesLoaded() && search.home && !home()}>
        <EmptyState>{t().missingHome}</EmptyState>
        <a class={styles.back} href="/">← {t().homes}</a>
      </Show>
      <Show when={view() !== "home" && home()}>
        <Show when={roomView() && details() && !room()}><EmptyState>{t().missingRoom}</EmptyState></Show>
        <Show when={view() === "chat" && details() && !details()?.assistantConfigured}><EmptyState>{t().noAssistant}</EmptyState></Show>
      </Show>
      <Show when={wide() && home()}>
        <div class={styles.choices}>
          <Field label={t().home}>{attrs => <select {...attrs} value={home()} disabled={busy()} onChange={e => setHome(e.currentTarget.value)}>
            <For each={homes()}>{item => <option value={item.id} selected={item.id === home()}>{item.name}</option>}</For>
          </select>}</Field>
          <Show when={details()?.rooms.length}>
            <Field label={t().room}>{attrs => <select {...attrs} value={selectedRoom()?.id ?? ""} disabled={busy()}
              onChange={e => setSearch({ home: home(), room: e.currentTarget.value, speaker: undefined, view: view() === "home" ? "room" : view() })}>
              <Show when={!selectedRoom()}><option value="" disabled>{t().missingRoom}</option></Show>
              <For each={details()?.rooms}>{item => <option value={item.id} selected={item.id === selectedRoom()?.id}>{item.name}</option>}</For>
            </select>}</Field>
          </Show>
        </div>
        <nav class={styles.homeNav} aria-label={homeName()}>
          <Show when={selectedRoom()}>{place => <>
            <a class="gw-button" aria-current={view() === "room" || view() === "home" ? "page" : undefined} href={href("room", place().id)}>{t().devices}</a>
            <a class="gw-button" aria-current={view() === "invite" ? "page" : undefined} href={href("invite", place().id)}>{t().invitations}</a>
          </>}</Show>
          <a class="gw-button" aria-current={view() === "timers" ? "page" : undefined} href={href("timers", room()?.id)}>{t().timers}</a>
          <Show when={details()?.assistantConfigured}><a class="gw-button" aria-current={view() === "chat" ? "page" : undefined} href={href("chat", room()?.id)}>{t().homeChat}</a></Show>
        </nav>
      </Show>
      <Show when={view() === "home" && (!search.home || home()) && (!wide() || !home())}>
      <section>
        <Show when={homesLoaded() && !homes().length}><EmptyState>{t().noHomes}</EmptyState></Show>
        <Show when={homes().length}>
          <Field label={t().home}>{attrs => <select {...attrs} value={home()} disabled={busy()} onChange={e => setHome(e.currentTarget.value)}>
            <For each={homes()}>{item => <option value={item.id} selected={item.id === home()}>{item.name}</option>}</For>
          </select>}</Field>
        </Show>
        <NameForm label={t().newHome} action={t().addHome} disabled={busy()} save={createHome} />
      </section>
      <Show when={home()}>
        <nav class={styles.homeNav} aria-label={homeName()}>
          <Show when={details()?.assistantConfigured}><a class="gw-button" href={href("chat")}>{t().homeChat}</a></Show>
          <a class="gw-button" href={href("timers")}>{t().timers}</a>
        </nav>
        <section>
          <h2>{t().rooms}</h2>
          <Show when={details()}><nav class={styles.rooms} aria-label={t().rooms}>
            <For each={details()?.rooms} fallback={<EmptyState>{t().noRooms}</EmptyState>}>{item =>
              <a href={href("room", item.id)}><gw-icon name="house" /><span>{item.name}</span><gw-icon name="chevronRight" /></a>
            }</For>
          </nav></Show>
          <NameForm label={t().newRoom} action={t().addRoom} disabled={busy()} save={createRoom} />
        </section>
      </Show>
      </Show>
      <Show when={view() === "invite" && room()}>
        <section class={styles.invitation}>
          <div class={styles.inviteDetails}>
            <dl class={styles.destination}><div><dt>{t().home}</dt><dd>{homeName()}</dd></div>
              <div><dt>{t().room}</dt><dd>{room()!.name}</dd></div></dl>
            <NameForm label={t().speaker} action={t().create} disabled={busy()} save={name => action(async () => {
              const destination = room()!.id;
              const source = home();
              const invitation = await api<RoomInvitation>(route() + "/invitations", "POST", { room: destination, name });
              if (home() === source && room()?.id === destination && view() === "invite") setIssued(invitation);
            })} />
          </div>
          <For each={issued() ? [issued()!] : []}>{result => <>
            <InvitationTransfer issued={result} place={homeName() + " · " + room()!.name} />
            <div class={styles.inviteDetails}>
              <CopyField label={t().invitation} hint={t().inviteHint} rows={3} value={JSON.stringify(result.invitation)} />
              <details><summary>{t().serverCertificate}</summary>
                <CopyField label={t().certificate} rows={5} value={result.certificate} />
              </details>
              <p>{t().expires} <time datetime={new Date(result.expires * 1000).toISOString()}>{new Date(result.expires * 1000).toLocaleTimeString(panel.language())}</time></p>
            </div>
          </>}</For>
        </section>
      </Show>
      <Show when={(view() === "room" || wide() && view() === "home") && visibleRoom()}>{place =>
        <section class={styles.room} aria-label={place().name}>
          <Show when={wide()}><h2>{t().devices} · {place().name}</h2></Show>
          <For each={devices()} keyed={d => d.id} fallback={<EmptyState>{place().name} · {t().noDevices}</EmptyState>}>{device =>
            <article class={styles.device}>
              <SpeakerIdentity name={device().name} location={place().name} />
              <div role="status"><StatusIndicator tone={device().revoked ? "error" : device().inventoryLive ? "success" : "neutral"}>
                {device().revoked ? t().revoked : device().inventoryLive ? t().online : t().offline}
              </StatusIndicator></div>
              <Show when={!device().revoked}>
                <a class="gw-button" href={href("timers", place().id, device().id)}>{t().roomTimer}<gw-icon name="chevronRight" /></a>
                <Button disabled={busy()} onClick={() => setRevoking(device())}>{t().revoke}</Button></Show>
              <Show when={device().lastInventory}>{snapshot => <Disclosure title={t().plugins}>
                <For each={snapshot().plugins} fallback={<p>{t().noPlugins}</p>}>{pkg => <p>{pkg.id} · {pkg.version} · {t().packageState[pkg.state]}</p>}</For>
              </Disclosure>}</Show>
            </article>
          }</For>
          <a class="gw-button" data-variant={devices().length ? "secondary" : "primary"} href={href("invite", place().id)}>{t().inviteSpeaker}</a>
        </section>
      }</Show>
      <Show when={wide() && home() && (view() === "home" || view() === "room")}>
        <section><h2>{t().addRoom}</h2>
          <Show when={details() && !details()?.rooms.length}><EmptyState>{t().noRooms}</EmptyState></Show>
          <NameForm label={t().newRoom} action={t().addRoom} disabled={busy()} save={createRoom} />
        </section>
        <Disclosure title={t().addHome}><NameForm label={t().newHome} action={t().addHome} disabled={busy()} save={createHome} /></Disclosure>
      </Show>
      <For each={view() === "chat" && details()?.assistantConfigured ? [home()] : []}>{id => <HomeChat home={id} />}</For>
      <For each={view() === "timers" && details() && home() ? [home()] : []}>{id => <HomeTimers home={id} details={details()} roomId={typeof search.room === "string" ? search.room : undefined} speakerId={typeof search.speaker === "string" ? search.speaker : undefined} />}</For>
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
