import "./panel-styles";
import { render } from "@solidjs/web";
import { createSignal, onSettled, Show } from "solid-js";
import { PanelContext, createPanel } from "./helpers/panel";
import { ProfilesPage, type Nearby, type ProfileHost } from "./pages/profiles/ProfilesPage";
import { readSelection, storageKey } from "./pages/profiles/profiles";

declare global {
  interface Window {
    __TAURI__: { core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> } };
  }
}

const invoke = window.__TAURI__.core.invoke;
const host: ProfileHost = {
  open: async (url, external, profile) => {
    if (external) await invoke("open_external", { url });
    else {
      const address = new URL(url);
      address.pathname = "/";
      window.location.assign(await invoke<string>("open_panel", {
        url: address.href,
        certificate: profile?.certificate,
        profiles: readSelection().profiles,
      }));
    }
  },
  discover: async speakerId => (await invoke<{ speakers: Nearby[] }>("plugin:device|discover", { speakerId })).speakers,
};

function Companion() {
  const panel = createPanel({ profilesOnly: true });
  const [ready, setReady] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  async function restore() {
    setFailed(false);
    try {
      if (localStorage.getItem(storageKey) === null) {
        const { profiles } = await invoke<{ profiles?: string }>("plugin:device|legacy_profiles");
        localStorage.setItem(storageKey, JSON.stringify(readSelection(profiles ?? null)));
      }
      setReady(true);
    } catch { setFailed(true); }
  }
  onSettled(() => { void restore(); });
  return <PanelContext value={panel}>
    <Show when={ready()} fallback={<main class="gw-page" aria-live="polite">
      <Show when={failed()} fallback={<p>{panel.t().profiles.loading}</p>}>
        <p>{panel.t().profiles.loadError}</p>
        <button class="gw-button" onClick={() => void restore()}>{panel.t().plugins.retry}</button>
      </Show>
    </main>}>
      <ProfilesPage host={host} />
    </Show>
  </PanelContext>;
}

render(() => <Companion />, document.getElementById("app")!);
