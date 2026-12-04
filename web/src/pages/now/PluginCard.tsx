import { useNavigate } from "@solidjs/router";
import { createEffect, createMemo, createSignal, Show, useContext } from "solid-js";
import { InlineError, StatusIndicator } from "../../components/ui-kit/Feedback";
import { Button } from "../../components/ui-kit/Button";
import type { Plugin } from "../../helpers/api";
import { DraftProtectionContext } from "../../helpers/drafts";
import { usePanel } from "../../helpers/panel";
import { loadPlugin, pluginPagePath, pluginRequest } from "../../helpers/plugins";
import styles from "./NowPage.module.css";

export function PluginCard(props: { plugin: Plugin; activity: (active: boolean) => void }) {
  const panel = usePanel();
  const navigate = useNavigate();
  const drafts = useContext(DraftProtectionContext);
  const [status, setStatus] = createSignal<"loading" | "ready" | "failed">("loading");
  const [attempt, setAttempt] = createSignal(0);
  const [container, setContainer] = createSignal<HTMLDivElement>();
  const page = () => props.plugin.pages.find(p => p.path === "") ?? props.plugin.pages[0];
  const title = () => props.plugin.title[panel.language()];
  const moduleKey = createMemo(() => [props.plugin.id, props.plugin.revision, panel.language(), page()?.id].join("/"));

  createEffect(() => [moduleKey(), container(), attempt()] as const, ([, element, retry]) => {
    if (!element) return;
    setStatus("loading");
    const plugin = props.plugin;
    const unmount = loadPlugin(plugin, element, {
      pageId: page()?.id ?? "", language: panel.language(),
      request: (path, method, body) => pluginRequest(plugin.id, path, method, body),
      navigate: path => { if (plugin.pages.some(p => p.path === path)) void navigate(pluginPagePath(plugin.id, path)); },
      protectDraft: dirty => drafts.register({ dirty, keptAt: path => path === "/" }),
      setNowActive: props.activity,
    }, () => {
      setStatus("failed");
      props.activity(false);
    }, "now", { ready: () => setStatus("ready"), attempt: retry });
    return () => { unmount(); props.activity(false); };
  });
  return <section class={styles.plugin} data-size={props.plugin.web?.now} aria-label={title()}>
    <h2><Show when={page()} fallback={<span>{title()}</span>}>{p =>
      <><a href={pluginPagePath(props.plugin.id, p().path)}>{title()}</a><span class={styles.plainTitle}>{title()}</span></>
    }</Show></h2>
    <gw-surface class={styles.cardBody} data-plugin={props.plugin.id}>
      <Show when={status() === "loading"}><div class={styles.cardLoading} role="status"><StatusIndicator tone="pending">{panel.t().now.loadingCard}</StatusIndicator></div></Show>
      <div ref={setContainer} hidden={status() !== "ready"} />
      <Show when={status() === "failed"}><InlineError>
        <p>{panel.t().now.cardFailed}</p><Button type="button" onClick={() => setAttempt(value => value + 1)}>{panel.t().plugins.retry}</Button>
      </InlineError></Show>
    </gw-surface>
  </section>;
}
