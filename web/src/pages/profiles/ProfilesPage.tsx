import { randomId } from "../../helpers/randomId";
import { createEffect, createSignal, For, onCleanup, onSettled, Show } from "solid-js";
import { Icon } from "../../components/icons";
import { Button } from "../../components/ui-kit/Button";
import { ConfirmDialog } from "../../components/ui-kit/ConfirmDialog";
import { Field } from "../../components/ui-kit/Field";
import { EmptyState, InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import { api } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { panelAddress, profileAddress, readSelection, storageKey, type ConnectionProfile, type ProfileMode, type Selection } from "./profiles";
import styles from "./ProfilesPage.module.css";

export interface Nearby { id: string; name: string; addresses: string[]; panelUrl: string }
export interface ProfileHost {
  open: (url: string, external: boolean, profile?: ConnectionProfile) => Promise<void>;
  discover: (speakerId?: string) => Promise<Nearby[]>;
}
const panelDiscovery = () => api<Nearby[]>("discovery/speakers");

export function ProfilesPage(props: { host?: ProfileHost }) {
  const panel = usePanel();
  const t = () => panel.t().profiles;
  const [selection, setSelection] = createSignal<Selection>({profiles: []});
  const [loaded, setLoaded] = createSignal(false);
  const [error, setError] = createSignal("");
  const [edit, setEdit] = createSignal<ConnectionProfile>();
  const [remove, setRemove] = createSignal<ConnectionProfile>();
  const [unopened, setUnopened] = createSignal<ConnectionProfile>();
  const [lookup, setLookup] = createSignal<{ profile: ConnectionProfile; external: boolean; state: "searching" | "missing" | "error" }>();
  const active = () => selection().profiles.find(p => p.id === selection().activeId);
  const lookupState = () => lookup()?.profile === active() ? lookup()?.state : undefined;
  const searching = (external: boolean) => lookupState() === "searching" && lookup()?.external === external;
  let lookupGeneration = 0;
  onCleanup(() => { lookupGeneration++; });
  const modeName = (mode: ProfileMode) => mode === "speaker" ? t().speaker : t().server;

  function load() {
    try { setSelection(readSelection()); setLoaded(true); setError(""); }
    catch { setLoaded(false); setError(t().loadError); }
  }
  onSettled(() => {
    load();
    const update = (event: StorageEvent) => { if (!event.key || event.key === storageKey) load(); };
    window.addEventListener("storage", update);
    return () => window.removeEventListener("storage", update);
  });
  function update(change: (current: Selection) => Selection) {
    try {
      const next = change(readSelection());
      localStorage.setItem(storageKey, JSON.stringify(next));
      setSelection(next); setError(""); return true;
    } catch { setError(t().saveError); return false; }
  }
  function save(profile: ConnectionProfile) {
    const saved = update(current => {
      const exists = current.profiles.some(p => p.id === profile.id);
      return { profiles: exists ? current.profiles.map(p => p.id === profile.id ? profile : p) : [...current.profiles, profile],
        activeId: current.activeId ?? profile.id };
    });
    if (saved) setEdit(undefined);
    return saved;
  }
  function add() {
    setEdit({ id: randomId(), name: "", address: "", mode: "speaker" });
  }
  async function openHosted(url: string, external: boolean, profile: ConnectionProfile) {
    try { setError(""); await props.host!.open(url, external, external ? undefined : profile); }
    catch { setError(t().deviceOpenFailed); }
  }
  function openBrowserTab(profile: ConnectionProfile, url: string) {
    setUnopened(undefined);
    let tab: Window | null = null;
    try {
      tab = window.open("about:blank", "_blank");
      if (!tab) { setUnopened(profile); return; }
      tab.opener = null;
      const link = tab.document.createElement("a");
      link.href = url;
      link.rel = "noreferrer";
      tab.document.body.append(link);
      link.click();
    } catch {
      tab?.close();
      setUnopened(profile);
    }
  }
  async function openProfile(event: MouseEvent, profile: ConnectionProfile, external = false) {
    if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    if (external && !props.host) {
      event.preventDefault();
      const url = panelAddress(profile);
      if (url) openBrowserTab(profile, url);
      return;
    }
    const saved = profileAddress(profile.address, "speaker");
    const id = profile.mode === "speaker" && saved?.protocol === "http:" && saved.pathname === "/" && !panel.builtinProvider()
      ? /^goodwin-([a-f0-9]{32})\.local$/.exec(saved.hostname)?.[1] : undefined;
    if (!id || !saved) {
      if (props.host) {
        event.preventDefault();
        const url = panelAddress(profile);
        if (url) await openHosted(url, external, profile);
      }
      return;
    }
    event.preventDefault();
    if (lookupState() === "searching") return;
    const generation = ++lookupGeneration;
    const current = () => generation === lookupGeneration && active() === profile;
    const target = { profile, external };
    setLookup({ ...target, state: "searching" });
    try {
      const speakers = props.host ? await props.host.discover(id) : await panelDiscovery();
      if (!current()) return;
      const match = speakers.find(speaker => speaker.id === id);
      const endpoint = match && profileAddress(match.panelUrl, "speaker");
      if (!match || !endpoint || endpoint.protocol !== "http:" || endpoint.hostname !== saved.hostname || endpoint.pathname !== "/") {
        setLookup({ ...target, state: "missing" }); return;
      }
      const ip = match.addresses.find(address => !address.includes(":")) ?? match.addresses.find(address => !address.toLowerCase().startsWith("fe80:"));
      if (external && !ip) { setLookup({ ...target, state: "missing" }); return; }
      if (ip) endpoint.hostname = ip.includes(":") ? `[${ip}]` : ip;
      if (props.host) { setLookup(undefined); await openHosted(endpoint.href, external, profile); }
      else { endpoint.pathname = "/station"; window.location.assign(endpoint.href); }
    } catch { if (current()) setLookup({ ...target, state: "error" }); }
  }
  createEffect(() => t().title, title => { document.title = title + " · Goodwin"; });
  return <main class={styles.page}>
    <header><a class={styles.brand} href="/" aria-label={panel.t().hostBack}><gw-mark aria-hidden="true" />Goodwin Companion</a></header>
    <h1>{t().connection}</h1>
    <Show when={error()}><InlineError>{error()}</InlineError></Show>
    <Show when={loaded()} fallback={<Show when={error()} fallback={
      <gw-surface class={styles.loading} role="status"><gw-icon aria-hidden="true" name="progress" />
        <div><gw-text kind="emphasis">{t().loading}</gw-text><gw-text kind="caption">{t().reading}</gw-text></div>
      </gw-surface>
    }><Button onClick={load}>{panel.t().plugins.retry}</Button></Show>}>
      <gw-surface class={styles.card}>
        <Show when={active()} fallback={<>
          <div class={styles.identity}><Icon name="link" /><div><gw-text kind="caption">{t().goodwinConnection}</gw-text><h2>{t().firstProfile}</h2></div></div>
          <p class={styles.description}>{t().empty}</p>
          <Button variant="primary" onClick={add}>{t().add}</Button>
        </>}>{profile => <>
          <div class={styles.identity}><Icon name={profile().mode} size={28} /><div>
            <gw-text kind="caption">{t().active} · {modeName(profile().mode)}</gw-text><h2>{profile().name}</h2></div></div>
          <gw-text kind="code">{profile().address}</gw-text>
          <div class={styles.actions}>
            <a class="gw-button" data-variant="primary" href={panelAddress(profile(), !props.host)} rel="noreferrer" target="_self"
              aria-busy={searching(false) ? "true" : undefined} onClick={event => void openProfile(event, profile())}>
              {searching(false) ? t().findingSpeaker : profile().mode === "speaker" ? t().manageSpeaker : t().manageServer}
            </a>
            <a class="gw-button" href={panelAddress(profile())} rel="noreferrer" target="_blank"
              aria-busy={searching(true) ? "true" : undefined} onClick={event => void openProfile(event, profile(), true)}>
              {searching(true) ? t().findingSpeaker : props.host ? t().openInBrowser : t().openWeb}
            </a>
          </div>
        </>}</Show>
      </gw-surface>
      <Show when={unopened() && unopened() === active()}>
        <InlineError>{t().openFailed}</InlineError>
      </Show>
      <Show when={lookupState() === "missing" || lookupState() === "error"}>
        <InlineError>{lookupState() === "missing" ? t().missingSpeaker : t().searchError}</InlineError>
      </Show>
      <Show when={selection().profiles.length}><section class={styles.list} aria-label={t().title}>
        <header class={styles.listHeading}><h2>{t().list}</h2><Button variant="quiet" onClick={add} aria-label={t().add}><gw-icon name="plus" aria-hidden="true" />{t().addShort}</Button></header>
        <For each={selection().profiles} keyed={p => p.id}>{profile => <gw-surface tone={profile().id === active()?.id ? "selected" : "card"} class={styles.row}>
          <button type="button" class={styles.pick} aria-pressed={profile().id === active()?.id ? "true" : "false"} onClick={() => update(current => ({...current,activeId:profile().id}))}>
            <Icon name={profile().id === active()?.id ? "check" : profile().mode} />
            <span><strong>{profile().name}</strong><gw-text kind="caption">{modeName(profile().mode)}</gw-text><gw-text kind="code">{profile().address}</gw-text></span>
          </button>
          <details class={styles.menu}><summary aria-label={t().actions + " · " + profile().name}><Icon name="more" /></summary>
            <div><Button onClick={e => { e.currentTarget.closest("details")!.open=false; setEdit(profile()); }}>{t().edit}</Button>
              <Button variant="danger" onClick={e => { e.currentTarget.closest("details")!.open=false; setRemove(profile()); }}>{t().delete}</Button></div></details>
        </gw-surface>}</For>
      </section></Show>
    </Show>
    <Show when={edit()}>{profile => <ProfileEditor host={props.host} profile={profile()} existing={selection().profiles.some(p=>p.id===profile().id)}
      onCancel={() => setEdit(undefined)} save={save} />}</Show>
    <ConfirmDialog open={!!remove()} title={t().deleteTitle} description={(remove()?.name ?? "") + " · " + t().deleteHint}
      cancel={panel.t().cancel} confirm={t().delete} onCancel={()=>setRemove(undefined)}
      onConfirm={() => { const id=remove()?.id; if (update(current => {
        const profiles=current.profiles.filter(p=>p.id!==id);
        return { profiles, activeId:current.activeId===id ? profiles[0]?.id : current.activeId };
      })) setRemove(undefined); }} />
  </main>;
}

function ProfileEditor(props: { host?: ProfileHost; profile: ConnectionProfile; existing: boolean; onCancel: () => void; save: (profile: ConnectionProfile) => boolean }) {
  const panel = usePanel();
  const t = () => panel.t().profiles;
  const [name, setName] = createSignal(props.profile.name);
  const [address, setAddress] = createSignal(props.profile.address);
  const [certificate, setCertificate] = createSignal(props.profile.certificate ?? "");
  const [mode, setMode] = createSignal(props.profile.mode);
  const [invalid, setInvalid] = createSignal(false);
  const [error, setError] = createSignal("");
  const [results, setResults] = createSignal<Nearby[]>();
  const [busy, setBusy] = createSignal(false);
  let dialog!: HTMLDialogElement;
  let generation = 0;
  onSettled(() => { dialog.showModal(); });
  onCleanup(() => { generation++; });
  async function search() {
    const serial = ++generation;
    setError(""); setResults(undefined); setBusy(true);
    try { const data = await (props.host?.discover ?? panelDiscovery)(); if (serial === generation) setResults(data); }
    catch { if (serial === generation) setError(t().searchError); }
    finally { if (serial === generation) setBusy(false); }
  }
  return <dialog ref={dialog} class={styles.editor} aria-labelledby="profile-title" onCancel={props.onCancel}>
    <form onSubmit={e => {
      e.preventDefault(); const url = profileAddress(address(),mode());
      if (!url || !name().trim()) { setInvalid(true); dialog.querySelector<HTMLInputElement>(!name().trim() ? "#profile-name" : "#profile-address")?.focus(); return; }
      const trusted = props.host && url.protocol !== "http:" ? certificate().trim() || undefined : undefined;
      if (!props.save({...props.profile,name:name().trim(),mode:mode(),address:url.href,certificate:trusted})) setError(t().saveError);
    }}>
      <gw-sheet-handle aria-hidden="true" />
      <h2 id="profile-title">{props.existing ? t().edit : t().newProfile}</h2>
      <fieldset class={styles.segment}><legend>{t().type}</legend>
        <For each={["server", "speaker"] as const}>{kind =>
          <label><input type="radio" name="profile-mode" value={kind} checked={mode() === kind} onChange={() => {
            generation++; setBusy(false); setResults(undefined); setError(""); setInvalid(false); setMode(kind);
          }} /><span>{kind === "speaker" ? t().speaker : t().server}</span></label>
        }</For>
      </fieldset>
      <Show when={mode()==="speaker" && (props.host || (panel.access()?.authorized && !panel.builtinProvider()))}>
        <Button type="button" disabled={busy()} onClick={() => void search()}>{t().find}</Button>
        <Show when={busy()}><StatusIndicator tone="pending">{t().searching}</StatusIndicator></Show>
        <For each={results()} fallback={<Show when={results()}><EmptyState>{t().noneFound}</EmptyState></Show>}>{speaker =>
          <Button type="button" onClick={()=>{ if (!name().trim()) setName(speaker.name); setAddress(speaker.panelUrl); setResults(undefined); }}>
            {speaker.name} · {speaker.addresses[0] ?? speaker.panelUrl}</Button>}</For>
      </Show>
      <Field id="profile-name" label={t().name} error={invalid() && !name().trim() ? t().nameError : undefined}>
        {attrs => <input {...attrs} maxlength={80} placeholder={t().exampleName} value={name()} onInput={e=>setName(e.currentTarget.value)} />}</Field>
      <Field id="profile-address" label={mode()==="speaker" ? t().speakerAddress : t().serverAddress} error={invalid() && !profileAddress(address(),mode()) ? t().addressError : undefined}>
        {attrs => <input {...attrs} inputmode="url" autocomplete="off" placeholder={mode()==="speaker" ? "http://192.0.2.14:8787" : "wss://goodwin.example:8790"}
          value={address()} onInput={e=>setAddress(e.currentTarget.value)} />}</Field>
      <Show when={props.host && (mode() === "server" || address().trim().startsWith("https://"))}>
        <Field label={panel.t().homeControl.certificate} hint={panel.t().homeControl.certHint}>
          {attrs => <textarea {...attrs} rows={2} maxlength={32768} spellcheck={false} value={certificate()}
            onInput={event => setCertificate(event.currentTarget.value)} />}
        </Field>
      </Show>
      <Show when={error()}><InlineError>{error()}</InlineError></Show>
      <Button type="submit" variant="primary">{panel.t().save}</Button>
      <Button type="button" onClick={props.onCancel}>{panel.t().cancel}</Button>
    </form>
  </dialog>;
}
