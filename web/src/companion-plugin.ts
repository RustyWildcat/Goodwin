import "./panel-styles";
import "./companion-plugin.css";
import { createEffect, createRoot } from "solid-js";
import { mountPluginModule, type PluginModule, type PluginContext } from "./helpers/plugins";
import type { PluginFrameContext, PluginFrameEvent, PluginFrameReply } from "./helpers/companion-plugin-bridge";

const host = document.getElementById("plugin")!;

function start(config: PluginFrameContext, port: MessagePort) {
  document.documentElement.lang = config.language;
  const send = (event: PluginFrameEvent) => port.postMessage(event);
  const callbacks = new Map<number, (reply: PluginFrameReply) => void>();
  let requestId = 0;
  const dirtyStates = new Map<symbol, boolean>();
  const sendDirty = () => send({ type: "dirty", value: [...dirtyStates.values()].some(Boolean) });
  const base = new URL("assets/", location.href);
  const asset = (path: string) => {
    const url = new URL(path, base);
    if (url.origin !== base.origin || !url.pathname.startsWith(base.pathname)) throw Error("plugin");
    return url.href;
  };
  port.onmessage = ({ data }: MessageEvent<PluginFrameReply>) => {
    callbacks.get(data.id)?.(data);
    callbacks.delete(data.id);
  };
  const context: PluginContext = {
    pageId: config.pageId,
    language: config.language,
    request: (path, method, body) => new Promise((resolve, reject) => {
      const id = ++requestId;
      callbacks.set(id, reply => {
        if (reply.ok) resolve(reply.value as never);
        else reject(Error(reply.error));
      });
      send({ type: "request", id, path, method, body });
    }),
    navigate: path => send({ type: "navigate", path }),
    setNowActive: value => send({ type: "active", value }),
    protectDraft: isDirty => createRoot(dispose => {
      const key = Symbol();
      createEffect(isDirty, value => { dirtyStates.set(key, value); sendDirty(); });
      return () => { dispose(); dirtyStates.delete(key); sendDirty(); };
    }),
  };
  for (const style of config.styles) {
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.href = asset(style);
    document.head.append(link);
  }
  const observer = new ResizeObserver(() => send({ type: "resize", height: host.getBoundingClientRect().height }));
  observer.observe(host);
  void import(/* @vite-ignore */ asset(config.entry)).then((module: PluginModule) => {
    let broken = false;
    const cleanup = mountPluginModule(module, host, context, () => {
      broken = true;
      send({ type: "failed" });
    }, config.view);
    if (!broken) send({ type: "ready" });
    window.addEventListener("pagehide", () => { observer.disconnect(); cleanup?.(); port.close(); }, { once: true });
  }).catch(() => send({ type: "failed" }));
}

function connect(event: MessageEvent<{ type: string; config: PluginFrameContext }>) {
  if (event.source !== parent || event.origin !== new URL(location.href).origin ||
      event.data?.type !== "goodwin-plugin" || !event.ports[0]) return;
  window.removeEventListener("message", connect);
  try { start(event.data.config, event.ports[0]); }
  catch { event.ports[0].postMessage({ type: "failed" }); }
}
window.addEventListener("message", connect);
