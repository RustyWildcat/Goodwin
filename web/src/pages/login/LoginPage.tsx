import { useNavigate } from "@solidjs/router";
import { createEffect, Show } from "solid-js";
import { Brand } from "../../components/Brand";
import { PanelPasswordForm } from "../../components/PanelPasswordForm";
import { Button } from "../../components/ui-kit/Button";
import { StatusIndicator } from "../../components/ui-kit/Feedback";
import { panelLocation } from "../../helpers/companion-panel";
import { api, type WifiStatus } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { type Language } from "../../helpers/words";
import { assistantPath, setupPath, stationPath } from "../../helpers/readiness";
import { settingsSectionPath } from "../settings/sections";
import styles from "./LoginPage.module.css";

export function LoginPage() {
  const panel = usePanel();
  const navigate = useNavigate();
  const setup = () => panel.access()?.setup_required === true;
  const title = () => setup() ? panel.t().setupTitle : panel.t().signInTitle;
  createEffect(title, text => { document.title = `${text} · Goodwin`; });

  async function enter(settingUp: boolean) {
    if (panel.server() || location.pathname !== "/") return;
    if (panel.builtinProvider()) {
      const wifi = await api<WifiStatus>("network").catch(() => undefined);
      if (wifi?.status === "setup") void navigate(settingsSectionPath("network"), { replace: true });
      else if (settingUp) void navigate(assistantPath, { replace: true });
    } else if (settingUp) {
      void navigate(panel.setupDismissed() ? stationPath : setupPath, { replace: true });
    }
  }

  async function skipPassword() {
    if (await panel.openAccess()) await enter(true);
  }

  return <main class={styles.entry}>
    <div class={styles.card}>
      <header class={styles.header} data-goodwin-host-header>
        <Brand />
        <select class={styles.language} aria-label={panel.t().language} value={panel.language()}
          onChange={event => panel.changeLanguage(event.currentTarget.value as Language)}>
          <option value="en">English</option><option value="ru">Русский</option>
        </select>
      </header>
      <Show when={panel.access()?.protected} fallback={<p role="status">{panel.status()}</p>}>
        <h1>{title()}</h1>
        <Show when={panel.accessNotice() !== "created"} fallback={<>
          <gw-surface tone="selected" class="gw-card" role="status">
            <StatusIndicator prominent tone="success">{panel.t().passwordCreated}</StatusIndicator>
            <p>{panel.t().panelProtected}</p>
          </gw-surface>
          <Button type="button" variant="primary" disabled={!panel.access()?.authorized} onClick={async () => {
            await enter(true);
            panel.dismissAccessNotice();
          }}>{panel.t().openControls}</Button>
        </>}>
          <Show when={panel.accessNotice() === "expired"}>
            <gw-surface tone="subtle" class="gw-card" role="status">
              <StatusIndicator prominent tone="neutral">{panel.t().signInAgain}</StatusIndicator>
              <p>{panel.t().sessionExpired}</p>
            </gw-surface>
          </Show>
          <div class={styles.context}>
            <strong>{panelLocation().host}</strong>
            <p>{panel.server() ? panel.t().homeControl.ownerAccess : setup() ? panel.t().setupAccount : panel.t().account}</p>
          </div>
          <Show when={setup()} fallback={<PanelPasswordForm mode="login" onSuccess={() => enter(false)} />}>
            <PanelPasswordForm mode="setup" onSkip={panel.server() ? undefined : skipPassword} />
          </Show>
        </Show>
      </Show>
      <a href="/profiles" class={styles.profiles}>{panel.t().profiles.title}</a>
    </div>
  </main>;
}
