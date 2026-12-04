import type { Plugin } from "./api";
import { mountPluginModule, type PluginContext, type PluginModule } from "./plugins";
import type { PluginFrameContext, PluginFrameEvent, PluginFrameReply } from "./companion-plugin-bridge";
import baseStyles from "../components/CompanionPluginFrame.module.css";

const bundled = new Map<string, () => Promise<PluginModule>>([
  ["alarms", () => import("../../../plugins/alarms/ui/index")],
  ["timers", () => import("../../../plugins/timers/ui/index")],
  ["weather", () => import("../../../plugins/weather/ui/index")],
  ["spotify", () => import("../../../plugins/spotify/ui/index")],
  ["memory", () => import("../../../plugins/memory/ui/index")],
  ["wake-dataset", () => import("../../../plugins/wake-dataset/ui/index")],
  ["vpn", () => import("../../../plugins/vpn/ui/index")],
]);
const styleFiles: ReadonlyMap<string, () => Promise<unknown>> = new Map([
  ["alarms", () => import("../../../plugins/alarms/ui/style.css")],
  ["timers", () => import("../../../plugins/timers/ui/style.css")],
  ["weather", () => import("../../../plugins/weather/ui/style.css")],
  ["spotify", () => import("../../../plugins/spotify/ui/style.css")],
  ["memory", () => import("../../../plugins/memory/ui/style.css")],
  ["wake-dataset", () => import("../../../plugins/wake-dataset/ui/style.css")],
]);

export function loadCompanionPlugin(plugin: Plugin, container: HTMLElement, context: PluginContext,
  failed: () => void, view: "page" | "now" = "page", options?: { ready: () => void }) {
  const load = bundled.get(plugin.id);
  if (!load) return loadIsolatedPlugin(plugin, container, context, failed, view, options);

  let stopped = false;
  let cleanup: void | (() => void);
  void Promise.all([load(), styleFiles.get(plugin.id)?.()]).then(([module]) => {
    if (stopped) return;
    let broken = false;
    cleanup = mountPluginModule(module, container, context, () => {
      broken = true;
      if (!stopped) failed();
    }, view);
    if (!broken) options?.ready();
  }).catch(() => { if (!stopped) failed(); });
  return () => {
    stopped = true;
    try { cleanup?.(); } finally { container.replaceChildren(); }
  };
}

function loadIsolatedPlugin(plugin: Plugin, container: HTMLElement, context: PluginContext,
  failed: () => void, view: "page" | "now", options?: { ready: () => void }) {
  const frame = document.createElement("iframe");
  frame.className = baseStyles.frame;
  frame.title = plugin.title[context.language] ?? plugin.id;
  frame.sandbox.add("allow-scripts");
  frame.referrerPolicy = "no-referrer";
  const channel = new MessageChannel();
  const abort = new AbortController();
  let stopped = false;
  let frameUrl: string | undefined;
  let dirty = false;
  const unregister = context.protectDraft(() => dirty);
  const timer = window.setTimeout(() => { if (!stopped) failed(); }, 20_000);

  const send = (reply: PluginFrameReply) => { if (!stopped) channel.port1.postMessage(reply); };
  channel.port1.onmessage = ({ data }: MessageEvent<PluginFrameEvent>) => {
    if (stopped || !data || typeof data !== "object") return;
    switch (data.type) {
      case "ready":
        window.clearTimeout(timer);
        options?.ready();
        return;
      case "failed":
        window.clearTimeout(timer);
        failed();
        return;
      case "resize":
        if (typeof data.height === "number" && Number.isFinite(data.height)) {
          frame.style.height = `${Math.min(16_000, Math.max(1, Math.ceil(data.height)))}px`;
        }
        return;
      case "active":
        context.setNowActive?.(data.value === true);
        return;
      case "dirty":
        dirty = data.value === true;
        return;
      case "navigate":
        if (typeof data.path === "string") context.navigate(data.path);
        return;
      case "request":
        if (!Number.isSafeInteger(data.id) || typeof data.path !== "string" || data.path.length > 2000 ||
            /%(?:2f|5c)|[\\]/i.test(data.path) ||
            (data.method !== undefined && !["GET", "POST", "PUT", "PATCH", "DELETE"].includes(data.method))) return;
        void context.request(data.path, data.method, data.body)
          .then(value => send({ id: data.id, ok: true, value }), error =>
            send({ id: data.id, ok: false, error: error instanceof Error ? error.message : "internal" }));
    }
  };
  const closeFrame = () => {
    if (frameUrl) void fetch(frameUrl.replace(/\/index\.html$/, ""), { method: "DELETE" }).catch(() => {});
  };
  void fetch("/companion/plugin-frame", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id: plugin.id, revision: plugin.revision }),
    signal: abort.signal,
  }).then(async response => {
    if (!response.ok) throw Error("plugin");
    const data = await response.json() as { url: string };
    if (!/^\/companion\/plugin-frame\/[a-f0-9-]{36}\/index\.html$/.test(data.url)) throw Error("plugin");
    frameUrl = data.url;
    if (stopped) { closeFrame(); return; }
    frame.addEventListener("load", () => {
      if (stopped || !frame.contentWindow) return;
      const config: PluginFrameContext = {
        entry: plugin.web!.entry, styles: plugin.web!.styles ?? [], pageId: context.pageId, language: context.language, view,
      };
      frame.contentWindow.postMessage({ type: "goodwin-plugin", config }, "*", [channel.port2]);
    }, { once: true });
    frame.src = frameUrl;
    container.replaceChildren(frame);
  }).catch(() => { if (!stopped) failed(); });
  return () => {
    stopped = true;
    abort.abort();
    window.clearTimeout(timer);
    unregister();
    channel.port1.close();
    channel.port2.close();
    frame.remove();
    closeFrame();
  };
}
