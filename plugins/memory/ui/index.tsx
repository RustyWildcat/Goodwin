import { createActionConfirmation } from "../../../web/src/components/ui-kit/confirmAction";
import { createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import type { PluginContext } from "../../../web/src/helpers/plugins";
import { words } from "./words";

type Subject = "user" | "assistant";
interface Fact { key: string; fact: string; topics: string }
interface Profile { facts: Fact[]; limit: number }
interface Draft extends Fact { original: Fact | null }

function same(a: Fact | null, b: Fact | null) {
  return a?.fact === b?.fact && a?.topics === b?.topics;
}

function newKey() {
  const bytes = crypto.getRandomValues(new Uint8Array(12));
  return "manual_" + Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
}

const encoder = new TextEncoder();
const bytes = (value: string) => encoder.encode(value.trim()).length;
const hasControl = (value: string) => /\p{Cc}/u.test(value.trim());

export default function MemoryPage({ language, request, protectDraft }: PluginContext) {
  const t = words[language];
  const confirmAction = createActionConfirmation();
  const [subject, setSubject] = createSignal<Subject>("user");
  const [profile, setProfile] = createSignal<Profile>();
  const [draft, setDraft] = createSignal<Draft | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [loadError, setLoadError] = createSignal(false);
  const [error, setError] = createSignal("");
  const [notice, setNotice] = createSignal("");
  const dirty = () => {
    const d = draft();
    return !!d && (d.fact !== (d.original?.fact ?? "") || d.topics !== (d.original?.topics ?? ""));
  };
  const current = createMemo(() => profile()?.facts.find(f => f.key === draft()?.key) ?? null);
  const changed = () => !same(draft()?.original ?? null, current());
  const full = () => !!profile() && profile()!.facts.length >= profile()!.limit;
  let generation = 0;
  let active = true;
  let factInput: HTMLInputElement | undefined;
  let addButton: HTMLButtonElement | undefined;
  let opener: HTMLElement | undefined;

  async function refresh(owner: Subject) {
    const ticket = ++generation;
    setLoading(true);
    try {
      const result = await request<Profile>(`/facts/${owner}`);
      if (active && generation === ticket) { setProfile(result); setLoadError(false); }
    } catch {
      if (active && generation === ticket) setLoadError(true);
    } finally {
      if (active && generation === ticket) setLoading(false);
    }
  }

  const visible = () => { if (!document.hidden && !busy()) void refresh(subject()); };
  document.addEventListener("visibilitychange", visible);
  const release = protectDraft(dirty);
  onCleanup(() => { active = false; document.removeEventListener("visibilitychange", visible); release(); });
  void refresh("user");

  async function choose(owner: Subject) {
    if (subject() === owner || busy() || (dirty() && !await confirmAction(t.discard, language === "ru" ? "Отбросить изменения" : "Discard changes", t.cancel))) return;
    setSubject(owner); setDraft(null); setProfile(undefined); setError(""); setNotice(""); setLoadError(false);
    void refresh(owner);
  }

  function edit(original: Fact | null, button: HTMLElement) {
    opener = button;
    setError(""); setNotice("");
    setDraft({ key: original?.key ?? newKey(), fact: original?.fact ?? "", topics: original?.topics ?? "", original });
    requestAnimationFrame(() => factInput?.focus());
  }

  function closeEditor() {
    setDraft(null); setError("");
    requestAnimationFrame(() => (opener?.isConnected ? opener : addButton)?.focus());
  }

  async function change(method: "PUT" | "DELETE", key: string, body: unknown) {
    if (busy()) return;
    const owner = subject();
    ++generation;
    setLoading(false); setBusy(true); setError(""); setNotice("");
    try {
      const result = await request<Profile>(`/facts/${owner}/${key}`, method, body);
      if (!active) return;
      setProfile(result); setLoadError(false);
      if (method === "PUT") closeEditor();
      else requestAnimationFrame(() => addButton?.focus());
      setNotice(method === "PUT" ? t.saved : t.removed);
    } catch (e) {
      if (!active) return;
      const code = e instanceof Error && "code" in e ? e.code : "";
      if (code === "fact_changed") {
        await refresh(owner);
        if (active && (method === "DELETE" || loadError())) setError(method === "DELETE" ? t.staleDelete : t.unavailable);
      } else {
        setError(code === "profile_full" ? t.full : t.failed);
      }
    } finally {
      if (active) setBusy(false);
    }
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const d = draft();
    if (!d) return;
    const fact = d.fact.trim(), topics = d.topics.trim();
    if (!fact || bytes(fact) > 320 || hasControl(fact)) { setError(t.invalidFact); factInput?.focus(); return; }
    if (bytes(topics) > 128 || hasControl(topics) || (topics && !/[\p{L}\p{N}]/u.test(topics))) { setError(t.invalidTopics); return; }
    void change("PUT", d.key, { fact, topics, previous: current() });
  }

  return <section class="memory-page">
    <gw-field class="gw-field"><label for="memory-profile" class="gw-field-label">{t.profiles}</label>
      <select id="memory-profile" class="gw-control" disabled={busy()} value={subject()} onChange={event => {
        choose(event.currentTarget.value === "assistant" ? "assistant" : "user");
        event.currentTarget.value = subject();
      }}><option value="user">{t.user}</option><option value="assistant">{t.assistant}</option></select>
    </gw-field>

    <Show when={draft()}>{d => <form class="memory-editor" onSubmit={submit}>
      <h2>{d().original ? t.editFact : t.newFact}</h2>
      <label class="gw-field"><span class="gw-field-label">{t.fact}</span>
        <input class="gw-control" ref={el => { factInput = el; }} required value={d().fact} disabled={busy()}
          onInput={e => { setDraft({ ...d(), fact: e.currentTarget.value }); setError(""); }} />
      </label>
      <label class="gw-field"><span class="gw-field-label">{t.topics}</span>
        <input class="gw-control" value={d().topics} disabled={busy()} aria-describedby="memory-topics-hint"
          onInput={e => { setDraft({ ...d(), topics: e.currentTarget.value }); setError(""); }} />
        <span id="memory-topics-hint" class="gw-field-hint">{t.topicsHint}</span>
      </label>
      <Show when={changed()}><div role="alert" class="memory-conflict">
        <Show when={current()} fallback={t.gone}>{f => <>{t.changed}<blockquote>{f().fact}<small>{f().topics}</small></blockquote></>}</Show>
      </div></Show>
      <Show when={error()}><p role="alert" class="gw-inline-error">{error()}</p></Show>
      <div class="memory-actions">
        <button type="submit" class="gw-button" data-variant="primary" disabled={busy() || (!dirty() && !changed())}>
          {busy() ? t.saving : changed() ? current() ? t.overwrite : t.restore : t.save}
        </button>
        <button type="button" class="gw-button" disabled={busy()} onClick={closeEditor}>{t.cancel}</button>
      </div>
    </form>}</Show>

    <div class="memory-list-head">
      <span>{profile() ? t.count(profile()!.facts.length, profile()!.limit) : ""}</span>
      <button type="button" class="gw-button" data-variant="quiet" disabled={loading() || busy()} onClick={() => void refresh(subject())}>{t.refresh}</button>
    </div>
    <div role="status" class="memory-status">{loading() ? t.loading : notice()}</div>
    <Show when={loadError()}><p role="alert" class="gw-inline-error">{t.unavailable}</p></Show>
    <Show when={!draft() && error()}><p role="alert" class="gw-inline-error">{error()}</p></Show>
    <Show when={profile()}>{p => <Show when={p().facts.length} fallback={
      <gw-empty-state class="gw-empty-state">{subject() === "user" ? t.emptyUser : t.emptyAssistant}</gw-empty-state>
    }>
      <ul class="memory-list"><For each={p().facts} keyed={f => f.key}>{f => <li>
        <div class="memory-record"><p>{f().fact}</p><Show when={f().topics}><small>{f().topics}</small></Show></div>
        <div class="memory-actions">
          <button type="button" class="gw-button" data-variant="quiet" disabled={!!draft() || busy()} onClick={e => edit(f(), e.currentTarget)}>{t.edit}</button>
          <button type="button" class="gw-button memory-delete" data-variant="quiet" disabled={!!draft() || busy()} onClick={async () => {
            const fact = f();
            if (await confirmAction(t.confirmDelete(fact.fact), t.remove, t.cancel)) void change("DELETE", fact.key, { previous: fact });
          }}>{t.remove}</button>
        </div>
      </li>}</For></ul>
    </Show>}</Show>
    <Show when={!draft()}><button type="button" ref={el => { addButton = el; }} class="gw-button memory-add" data-variant="primary"
      disabled={!profile() || busy() || full()} onClick={e => edit(null, e.currentTarget)}>{t.add}</button></Show>
  </section>;
}
