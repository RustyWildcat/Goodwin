import { createEffect, createSignal, For, Show } from "solid-js";
import { Button } from "../../components/ui-kit/Button";
import { Field } from "../../components/ui-kit/Field";
import { InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import { api, ApiError, type CatalogPlugin, type RegistryAction } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { errorLabel } from "../../helpers/words";
import styles from "./PluginsPage.module.css";

const realtime = ["gpt-live", "gemini-live", "qwen-omni-realtime", "elevenlabs-live"];

export function PackageRegistry(props: { provider?: "pipeline" | "realtime" }) {
  const panel = usePanel();
  const words = () => panel.t().plugins;
  const [entries, setEntries] = createSignal<CatalogPlugin[]>();
  const [url, setUrl] = createSignal("");
  const [error, setError] = createSignal("");
  const [notice, setNotice] = createSignal("");
  const [working, setWorking] = createSignal(false);
  const disabled = () => working() || panel.pending() || !panel.reachable();
  let generation = 0;

  async function load() {
    const current = ++generation;
    setError("");
    try {
      const list = await api<CatalogPlugin[]>("plugin-registry");
      if (current === generation) setEntries(list);
    } catch (reason) {
      if (current === generation) setError(reason instanceof ApiError ? reason.code : "internal");
    }
  }
  createEffect(() => panel.reachable(), reachable => { if (reachable) void load(); });

  async function perform(action: RegistryAction, success?: string) {
    if (disabled()) return;
    setWorking(true);
    setError("");
    setNotice("");
    try {
      if (await panel.registryAction(action, setError)) {
        if (action.action === "add" && action.url === url().trim()) setUrl("");
        await load();
        setNotice(success ?? "");
      }
    } finally { setWorking(false); }
  }

  function rows(official: boolean) {
    return (entries() ?? []).filter(entry => entry.official === official && (!props.provider ||
      (props.provider === "pipeline" ? entry.id === "openai-compatible" : realtime.includes(entry.id))));
  }

  function list(official: boolean) {
    return <Show when={rows(official).length}><ul class={styles.list}>
      <For each={rows(official)} keyed={entry => entry.id}>{item => {
        const installed = () => panel.snapshot()?.plugins.find(plugin => plugin.id === item().id);
        const conflict = () => Boolean(installed()?.repository) && installed()?.repository !== item().repository;
        const available = () => !installed() || (item().update_status === "available" && item().installed_version === installed()?.version);
        return <li class={styles.catalogRow}>
          <div class={styles.details}>
            <strong>{item().title[panel.language()]}</strong>
            <div class={styles.metadata}>
              <span>{item().version} · {item().target}</span>
              <Show when={!official}><span>{item().repository}</span></Show>
            </div>
          </div>
          <div class="gw-row">
            <Show when={item().compatible && !conflict()} fallback={<span class={styles.note}>{conflict() ? words().otherSource : words().incompatible}</span>}>
              <Show when={available()} fallback={<StatusIndicator tone="neutral">{words().installedState}</StatusIndicator>}>
                <Button type="button" disabled={disabled() || !panel.snapshot()} onClick={() => void perform({
                  action: "install", id: item().id, repository: item().repository, version: item().version, from: installed()?.version,
                }, words().installedNotice(item().title[panel.language()]))}>
                  {installed() ? words().updateTo(item().version) : words().install}
                </Button>
              </Show>
            </Show>
            <Show when={!official}>
              <Button type="button" variant="quiet" disabled={disabled()}
                onClick={() => void perform({ action: "check", repository: item().repository }, words().releaseChecked)}>{words().checkRelease}</Button>
              <Button type="button" variant="quiet" disabled={disabled()} onClick={() => void perform({
                action: "forget", id: item().id, repository: item().repository,
              }, words().sourceRemoved)}>{words().forgetSource}</Button>
            </Show>
          </div>
        </li>;
      }}</For>
    </ul></Show>;
  }

  return <section class={styles.registry} aria-label={words().catalog}>
    <Show when={!props.provider}>
      <h2>{words().community}</h2>
      <form class={styles.sourceForm} onSubmit={event => {
        event.preventDefault();
        void perform({ action: "add", url: url().trim() }, words().sourceAdded);
      }}>
        <Field label={words().repository}>{control => <input {...control} type="url" required
          placeholder="https://github.com/owner/repository" value={url()} onInput={event => setUrl(event.currentTarget.value)} />}</Field>
        <Button type="submit" disabled={disabled() || !url().trim()}>{words().addSource}</Button>
      </form>
    </Show>
    <div role="status">
      <Show when={working() || (!entries() && !error())}>
        <StatusIndicator tone="pending">{working() ? words().working : words().listLoading}</StatusIndicator>
      </Show>
      <Show when={!working() && notice()}>{notice()}</Show>
    </div>
    <Show when={error()}>{code => <div><InlineError>{errorLabel(panel.t(), code())}</InlineError>
      <Show when={!entries()}><Button type="button" onClick={() => void load()}>{words().retry}</Button></Show>
    </div>}</Show>
    <Show when={!props.provider}>{list(false)}<h2>{words().official}</h2></Show>
    {list(true)}
  </section>;
}
