import { useLocation, useNavigate } from "@solidjs/router";
import { createEffect, createMemo, createSignal, Show, useContext } from "solid-js";
import { PageHeader } from "../../components/PageHeader";
import { EmptyState, InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import { usePanel } from "../../helpers/panel";
import { DraftProtectionContext } from "../../helpers/drafts";
import { loadPlugin, pluginPagePath, pluginRequest, pluginSettingsPath } from "../../helpers/plugins";
import { PluginSettingsLink } from "./PluginSettingsLink";
import styles from "./ExtensionPage.module.css";

export function ExtensionPage() {
  const panel = usePanel();
  const location = useLocation();
  const navigate = useNavigate();
  const drafts = useContext(DraftProtectionContext);
  const [status, setStatus] = createSignal<"loading" | "ready" | "failed">("loading");
  const [attempt, setAttempt] = createSignal(0);
  const [container, setContainer] = createSignal<HTMLElement>();
  const path = () => location.pathname.replace(/\/$/, "");
  const currentPlugin = createMemo(() => panel.snapshot()?.plugins.find(entry => entry.id === path().split("/")[2]));
  const selection = createMemo(() => {
    const plugin = currentPlugin();
    const page = plugin?.pages.find(page => pluginPagePath(plugin.id, page.path) === path());
    return plugin?.web && plugin.revision && page ? { plugin, page } : undefined;
  }, { equals: (previous, next) => previous?.plugin.id === next?.plugin.id && previous?.plugin.revision === next?.plugin.revision && previous?.page.id === next?.page.id });

  createEffect(() => {
    const plugin = currentPlugin();
    return plugin?.has_settings && !plugin.web && path() === pluginPagePath(plugin.id, "") ? plugin.id : undefined;
  }, id => {
    if (id) void navigate(pluginSettingsPath(id), { replace: true });
  });

  createEffect(() => {
    const selected = selection();
    const target = container();
    return selected && target ? { ...selected, target, language: panel.language(), attempt: attempt() } : undefined;
  }, mounted => {
    setStatus("loading");
    if (!mounted) return;
    const { plugin, page, language, target } = mounted;
    return loadPlugin(plugin, target, {
      pageId: page.id,
      language,
      request: (path, method, body) => pluginRequest(plugin.id, path, method, body),
      protectDraft: dirty => drafts.register({
        dirty, keptAt: pathname => pathname.replace(/\/$/, "") === pluginPagePath(plugin.id, page.path),
      }),
      navigate: path => {
        if (plugin.pages.some(page => page.path === path)) void navigate(pluginPagePath(plugin.id, path));
      },
    }, () => setStatus("failed"), "page", { ready: () => setStatus("ready"), attempt: mounted.attempt });
  });

  return <>
    <PageHeader context={{ href: "/plugins", label: panel.t().plugins.title }} showMicrophone={false} showRequestStatus={false}
      title={selection()?.page.title[panel.language()] ?? panel.t().plugins.title}>
      <Show when={selection()?.plugin.has_settings && selection()?.plugin}>
        {plugin => <PluginSettingsLink plugin={plugin()} quiet />}
      </Show>
    </PageHeader>
    <section class={["gw-page", styles.body]}>
      <Show when={!panel.snapshot() || (selection() && status() === "loading")}>
        <div role="status"><StatusIndicator tone="pending">{panel.t().plugins.loading}</StatusIndicator></div>
      </Show>
      <div ref={setContainer} hidden={!selection() || status() === "failed"} />
      <Show when={panel.snapshot() && !selection()}><EmptyState>
        <p>{panel.t().plugins.missing}</p><a class="gw-button" href="/plugins">{panel.t().plugins.back}</a>
      </EmptyState></Show>
      <Show when={selection() && status() === "failed"}><InlineError>
        <p>{panel.t().plugins.loadError}</p>
        <button type="button" class="gw-button" onClick={() => setAttempt(value => value + 1)}>{panel.t().plugins.retry}</button>
      </InlineError></Show>
    </section>
  </>;
}
