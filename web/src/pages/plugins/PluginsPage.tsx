import { useSearchParams } from "@solidjs/router";
import { createMemo, createSignal, For, Show } from "solid-js";
import { Icon, PluginNavigationIcon } from "../../components/icons";
import { PageHeader } from "../../components/PageHeader";
import { Button } from "../../components/ui-kit/Button";
import { ConfirmDialog } from "../../components/ui-kit/ConfirmDialog";
import { Field } from "../../components/ui-kit/Field";
import { EmptyState, InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import type { Plugin, PluginNetworkRoute } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { pluginLandingPage, pluginPagePath, pluginSettingsPath } from "../../helpers/plugins";
import { setupPath } from "../../helpers/readiness";
import { errorLabel } from "../../helpers/words";
import styles from "./PluginsPage.module.css";
import { PackageRegistry } from "./PackageRegistry";
import { createPluginUpdates } from "./updates";

function landingPage(plugin: Plugin) {
  const page = pluginLandingPage(plugin);
  return page && pluginPagePath(plugin.id, page.path);
}

function catalogIcon(plugin: Plugin) {
  return plugin.pages.find(page => page.navigation && page.icon)?.icon ?? (plugin.providers?.length ? "sparkles" : "plug");
}

export function PluginsPage() {
  const panel = usePanel();
  const [removing, setRemoving] = createSignal<{ id: string; title: string }>();
  const [uploading, setUploading] = createSignal("");
  const [deleting, setDeleting] = createSignal(false);
  const [expanded, setExpanded] = createSignal("");
  const [routing, setRouting] = createSignal("");
  const [routeError, setRouteError] = createSignal<{ id: string; code: string }>();
  const words = () => panel.t().plugins;
  const updates = createPluginUpdates();
  const installed = () => panel.snapshot()?.plugins;
  const [search, setSearch] = useSearchParams();
  const catalogOpen = () => panel.device()?.plugin_registry && search.view === "catalog";
  const query = () => typeof search.q === "string" ? search.q : "";
  const matches = createMemo(() => {
    const plugins = installed() ?? [];
    const term = query().trim().toLowerCase();
    if (!term) return plugins;
    const language = panel.language();
    return plugins.filter(plugin => plugin.title[language].toLowerCase().includes(term) || plugin.id.includes(term)
      || plugin.pages.some(page => page.navigation && page.title[language].toLowerCase().includes(term)));
  });
  const pending = () => panel.pending() || !panel.reachable();
  let archive!: HTMLInputElement;
  let uploadButton: HTMLButtonElement | undefined;
  let removeTrigger: HTMLElement | undefined;

  async function route(plugin: Plugin, selected: PluginNetworkRoute) {
    if (routing() || pending()) return;
    setRouting(plugin.id);
    setRouteError(undefined);
    try {
      await panel.setPluginRoute(plugin, selected, code => setRouteError({ id: plugin.id, code }));
    } finally {
      setRouting("");
    }
  }

  async function remove() {
    const target = removing();
    if (!target || pending() || deleting()) return;
    setDeleting(true);
    try {
      if (await panel.removePlugin(target.id)) setRemoving(undefined);
    } finally {
      setDeleting(false);
    }
  }

  return <>
    <PageHeader title={words().title} />
    <section class={["gw-page", styles.catalog]} aria-label={words().title}>
      <Show when={panel.pluginPackages()} fallback={<gw-surface class="gw-card" tone="subtle">
        <StatusIndicator prominent tone="neutral">{words().packagesUnavailable}</StatusIndicator>
        <p>{words().packagesUnsupported}</p>
      </gw-surface>}>
      <Show when={panel.device()?.plugin_registry}>
        <nav class="gw-row" aria-label={words().title}>
          <a class="gw-button" href="/plugins" aria-current={!catalogOpen() ? "page" : undefined}>{words().installed}</a>
          <a class="gw-button" href="/plugins?view=catalog" aria-current={catalogOpen() ? "page" : undefined}>{words().catalog}</a>
        </nav>
      </Show>
      <Show when={!catalogOpen()} fallback={<PackageRegistry />}>
      <div class={styles.upload}>
        <div>
          <Button ref={node => { uploadButton = node; }} type="button" variant="primary" disabled={pending()}
            onClick={() => archive.click()}><Icon name="plus" size={17} />{words().upload}</Button>
          <input ref={archive} type="file" hidden accept=".tar.gz,.tgz,application/gzip" onChange={event => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (file && !uploading()) {
              setUploading(file.name);
              void panel.uploadPlugin(file).finally(() => setUploading(""));
            }
          }} />
        </div>
        <Show when={uploading()}>{name => <div role="status"><StatusIndicator tone="pending">{words().uploading} · {name()}</StatusIndicator></div>}</Show>
        <p class={styles.note}>{words().archive}</p>
      </div>
      <Show when={panel.device()?.plugin_registry}>
        <div class="gw-row">
          <Button type="button" disabled={updates.busy() || !installed()?.length} onClick={() => void updates.check()}>
            {updates.checking() ? words().checkingUpdates : words().checkRelease}
          </Button>
          <span role="status">{updates.checked() ? words().updatesChecked : ""}</span>
        </div>
        <Show when={updates.error()}>{code => <InlineError>{errorLabel(panel.t(), code())}</InlineError>}</Show>
      </Show>
      <Show when={panel.stageIssue("chat")?.kind === "install"}>
        <p class={styles.note}><a href={setupPath}>{panel.t().firstRun.install}</a></p>
      </Show>
      <Show when={!removing() && panel.error()}><InlineError>{errorLabel(panel.t(), panel.error())}</InlineError></Show>
      <Show when={(installed()?.length ?? 0) >= 6 || query()}>
        <label class={styles.search}>
          <Icon name="search" size={18} />
          <input type="search" aria-label={words().search} placeholder={words().search}
            value={query()} onInput={event => setSearch({ q: event.currentTarget.value }, { replace: true })} />
        </label>
      </Show>
      <div role="status">
        <Show when={!installed()}><StatusIndicator tone="pending">{words().listLoading}</StatusIndicator></Show>
        <Show when={installed()?.length === 0}><EmptyState>{words().empty}</EmptyState></Show>
        <Show when={installed()?.length && !matches().length}><EmptyState>{words().noMatches}</EmptyState></Show>
      </div>
      <Show when={matches().length}>
        <ul class={styles.list}>
          <For each={matches()} keyed={plugin => plugin.id}>
            {plugin => {
              const title = () => plugin().title[panel.language()];
              const open = () => expanded() === plugin().id;
              const actionsId = `actions-${plugin().id}`;
              let trigger!: HTMLButtonElement;
              function closeActions() {
                setExpanded("");
                trigger.focus();
              }
              const enabled = () => plugin().status !== "disabled";
              const changing = () => ["starting", "updating", "removing"].includes(plugin().status);
              const landing = () => landingPage(plugin());
              const settings = () => plugin().has_settings || (plugin().web && plugin().pages.some(page => page.path === "settings"))
                ? pluginSettingsPath(plugin().id) : undefined;
              const pinned = () => panel.pinnedPlugins().includes(plugin().id);
              const networkRoute = () => plugin().network_route ?? (plugin().vpn ? "vpn" : "direct");
              const availableRoutes = (): PluginNetworkRoute[] => plugin().network_routes
                ?? (plugin().vpn !== undefined && installed()?.some(entry => entry.id === "vpn" && entry.status === "ready")
                  ? ["direct", "vpn"] : ["direct"]);
              const routeAvailable = () => availableRoutes().includes(networkRoute());
              const showRoute = () => availableRoutes().length > 1 || networkRoute() !== "direct";
              const extraPages = () => plugin().web && plugin().revision
                ? plugin().pages.filter(page => page.navigation && ![landing(), settings()].includes(pluginPagePath(plugin().id, page.path))) : [];
              return <li class={styles.item} data-status={plugin().status} onKeyDown={event => {
                if (event.key === "Escape" && open()) closeActions();
              }}>
                <div class={styles.identity}>
                  <span class={styles.tile} data-icon={catalogIcon(plugin())} aria-hidden="true">
                    <PluginNavigationIcon name={catalogIcon(plugin())} />
                  </span>
                  <div class={styles.details}>
                    <h2><Show when={landing() || settings()} fallback={title()}>
                      {href => <a href={href()} aria-label={`${landing() ? words().open : words().configure} · ${title()}`}>
                        {title()}
                      </a>}
                    </Show></h2>
                    <div class={styles.metadata}>
                      <span>{plugin().version}</span>
                      <Show when={panel.device()?.plugin_registry}><span>{plugin().repository ?? words().localArchive}</span></Show>
                      <Show when={!plugin().repository && updates.repository(plugin().id)}>{repo =>
                        <span>{words().updateSource(repo())}</span>
                      }</Show>
                      <StatusIndicator tone={!enabled() ? "neutral" : plugin().status === "ready" ? "success" : plugin().status === "error" ? "error" : "pending"}>
                        {words().status[plugin().status]}
                      </StatusIndicator>
                    </div>
                  </div>
                </div>
                <div class={styles.actions}>
                  <button ref={trigger} type="button" aria-expanded={open() ? "true" : "false"} aria-controls={actionsId}
                    title={words().actions} aria-label={`${words().actions} · ${title()}`}
                    onClick={() => setExpanded(open() ? "" : plugin().id)}>
                    <Icon name="more" />
                  </button>
                </div>
                <Show when={updates.candidate(plugin())}>{source =>
                  <div class={styles.updateAction}><Button type="button" disabled={updates.busy() || changing()}
                    onClick={() => void updates.update(plugin())}>
                    {updates.updating() === plugin().id ? words().updatingPackage : words().updateTo(source().version)}
                  </Button></div>
                }</Show>
                <Show when={updates.message(plugin())}>{message =>
                  <span class={styles.updateNote}>{message()}</span>
                }</Show>
                <Show when={showRoute()}>
                  <Field class={styles.routeField} label={words().networkRoute}
                    hint={routeAvailable() ? undefined : words().routeUnavailable(words().routes[networkRoute()])}>{control => <select {...control}
                    aria-label={`${words().networkRoute} · ${title()}`} disabled={pending() || changing()}
                    aria-busy={routing() === plugin().id ? "true" : "false"} value={networkRoute()} onChange={event => {
                      const selected = event.currentTarget.value as PluginNetworkRoute;
                      event.currentTarget.value = networkRoute();
                      if (selected !== networkRoute()) void route(plugin(), selected);
                    }}>
                    <For each={availableRoutes()}>{option => <option value={option} selected={option === networkRoute()}>{words().routes[option]}</option>}</For>
                    <Show when={!routeAvailable()}>
                      <option value={networkRoute()} selected disabled>{words().routes[networkRoute()]}</option>
                    </Show>
                  </select>}</Field>
                </Show>
                <div id={actionsId} class={styles.options} hidden={!open()} role="group" aria-label={`${words().actions} · ${title()}`}>
                  <button type="button" disabled={pending() || Boolean(routing()) || changing()} onClick={() => {
                    closeActions();
                    void panel.setPluginEnabled(plugin().id, !enabled());
                  }}><Icon name="power" size={16} />{enabled() ? words().disable : words().enable}</button>
                  <Show when={landing() && settings()}>{href =>
                    <a href={href()}><Icon name="settings" size={16} />{words().configure}</a>
                  }</Show>
                  <Show when={landing()}>
                    <button type="button" onClick={() => {
                      panel.togglePluginPin(plugin().id);
                      closeActions();
                    }}>
                      <Icon name="bookmark" size={16} />{pinned() ? panel.t().now.unpin : panel.t().now.pin}
                    </button>
                  </Show>
                  <button type="button" class={styles.remove} disabled={pending()} onClick={() => {
                    removeTrigger = trigger;
                    closeActions();
                    panel.clearError();
                    setRemoving({ id: plugin().id, title: title() });
                  }}><Icon name="trash" size={16} />{words().remove}</button>
                </div>
                <Show when={extraPages().length}>
                  <div class={styles.pages}><For each={extraPages()}>{page =>
                    <a href={pluginPagePath(plugin().id, page.path)}>{page.title[panel.language()]}</a>
                  }</For></div>
                </Show>
                <Show when={plugin().error}>
                  {code => <InlineError announce={false}>{errorLabel(panel.t(), code())}</InlineError>}
                </Show>
                <Show when={routeError()?.id === plugin().id && routeError()?.code}>
                  {code => <InlineError>{code() === "invalid_settings" ? words().routeSelectionUnavailable : errorLabel(panel.t(), code())}</InlineError>}
                </Show>
              </li>;
            }}
          </For>
        </ul>
      </Show>
      </Show>
      </Show>
    </section>
    <ConfirmDialog open={Boolean(removing())} title={words().removeTitle}
      description={words().confirm(removing()?.title ?? "")}
      cancel={words().cancel} confirm={deleting() ? words().removing : words().remove} disabled={pending()} busy={deleting()}
      error={removing() && panel.error() ? errorLabel(panel.t(), panel.error()) : undefined}
      onConfirm={() => void remove()} onCancel={() => {
        setRemoving(undefined);
        panel.clearError();
      }}
      onClose={() => (removeTrigger?.isConnected ? removeTrigger : uploadButton)?.focus()} />
  </>;
}
