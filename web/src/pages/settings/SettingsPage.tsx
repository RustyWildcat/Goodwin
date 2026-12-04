import { useLocation } from "@solidjs/router";
import { createEffect, createMemo, For, Show } from "solid-js";
import { Icon } from "../../components/icons";
import { PageHeader } from "../../components/PageHeader";
import { ButtonLink } from "../../components/ui-kit/Button";
import { StatusIndicator } from "../../components/ui-kit/Feedback";
import { usePanel } from "../../helpers/panel";
import { errorLabel, type Language } from "../../helpers/words";
import { capabilities, setupPath } from "../../helpers/readiness";
import { pluginSettingsPath } from "../../helpers/plugins";
import { AssistantForm } from "./components/AssistantForm";
import { AssistantLanguagesForm } from "./components/AssistantLanguagesForm";
import { BuiltinProviderForm } from "./components/BuiltinProviderForm";
import { HomeServerPairing } from "./components/HomeServerPairing";
import { WifiForm } from "./components/WifiForm";
import { CoreUpdate } from "./components/CoreUpdate";
import { FirmwareUpdate } from "./components/FirmwareUpdate";
import { DiagnosticLogs } from "./components/DiagnosticLogs";
import { SystemResources } from "./components/SystemResources";
import { WakeWordSettings } from "./components/WakeWordSettings";
import { WakeProbe } from "./components/WakeProbe";
import { MicrophoneGainForm } from "./components/MicrophoneGainForm";
import { SpeakerVolumeForm } from "./components/SpeakerVolumeForm";
import { DialogueForm } from "./components/DialogueForm";
import { PanelAccessControls } from "./components/PanelAccessControls";
import { SystemPromptForm } from "./components/SystemPromptForm";
import { EmbeddedVoiceDiagnostics, isVoiceTest, LastVoiceRequest, VoiceCheck } from "./components/VoiceCheck";
import { settingsSectionPath, settingsSections } from "./sections";
import styles from "./SettingsPage.module.css";

export function SettingsPage() {
  const panel = usePanel();
  const route = useLocation();
  const pending = () => panel.pending() || !panel.reachable();
  const missingStage = () => capabilities.map(capability => panel.stageIssue(capability))
    .find(issue => issue && issue.kind !== "checking");
  const sections = () => settingsSections.filter(section => (section.id !== "network" || panel.hasWifiSettings())
    && (section.id !== "home-server" || panel.canPair()));
  const active = createMemo(() => {
    const path = route.pathname.replace(/\/$/, "");
    return sections().find(section => settingsSectionPath(section.id) === path);
  });
  const modelsView = () => active()?.id === "activation" && new URLSearchParams(route.search).get("view") === "models";
  const dialogueView = () => active()?.id === "assistant" && new URLSearchParams(route.search).get("view") === "dialogue";
  const assistantVisited = createMemo<boolean>(visited => visited === true || active()?.id === "assistant");
  const focusStage = createMemo(() => {
    if (active()?.id !== "assistant") return undefined;
    const requested = new URLSearchParams(route.search).get("stage");
    return capabilities.find(capability => requested === capability);
  });
  const stageView = () => !panel.builtinProvider() && (panel.snapshot()?.settings.assistant.engine === "pipeline" || focusStage() === "chat")
    ? focusStage() : undefined;
  let body!: HTMLDivElement;

  createEffect(() => active()?.id, (section, previous) => {
    if (!section && !previous) return;
    body.scrollTop = 0;
    const target = section ? "panel-page-title" : `settings-link-${previous}`;
    if (!focusStage()) document.getElementById(target)?.focus({ preventScroll: Boolean(section) });
  });

  return <>
    <PageHeader title={active()?.id === "panel" ? panel.t().panelAccess : active()?.id === "update" && panel.builtinProvider() ? panel.t().embedded.firmwareTitle
      : modelsView() ? panel.t().modelCatalog : stageView() ? panel.t().stageTitles[stageView()!] : dialogueView() ? panel.t().dialoguePage : panel.builtinProvider() && active()?.id === "assistant"
      ? panel.t().embedded.provider : panel.t()[active()?.title ?? "settings"]}
      context={modelsView() ? { href: "/settings/activation", label: panel.t().activation }
        : dialogueView() || stageView() ? { href: "/settings/assistant", label: panel.t().assistant }
        : active() ? { href: "/settings", label: panel.t().settings } : { href: "/station", label: panel.t().station }}
      showMicrophone={!active()} showRequestStatus={!active() || Boolean(panel.snapshot()?.active && !isVoiceTest(panel.snapshot()?.active))} />
    <div ref={body} class={["gw-page", (!active() || active()?.id === "diagnostics") && styles.directoryPage]}>
      <nav class={styles.directory} aria-label={panel.t().settings} hidden={!!active()}>
        <For each={["voiceSettings", "station", "maintenance"] as const}>{group =>
          <gw-surface class={styles.directoryGroup}>
            <h2>{panel.t()[group]}</h2>
            <For each={sections().filter(section => section.group === group)}>{section =>
              <a id={`settings-link-${section.id}`} class={styles.destination} href={settingsSectionPath(section.id)}>
                <span class={styles.destinationText}>
                  <strong>{panel.builtinProvider() && section.id === "update" ? panel.t().embedded.firmwareTitle
                    : panel.builtinProvider() && section.id === "assistant" ? panel.t().embedded.provider : panel.t()[section.title]}</strong>
                  <small>{panel.builtinProvider() && section.id === "assistant" ? panel.t().embedded.providerDescription : panel.t()[section.description]}</small>
                </span>
                <Icon name="chevronRight" size={17} />
              </a>
            }</For>
          </gw-surface>
        }</For>
      </nav>
      <For each={sections()}>{section =>
        <section class={styles.section} aria-labelledby="panel-page-title" hidden={active()?.id !== section.id}>
          {section.id === "activation" && <Show when={panel.snapshot()}>{state => <>
            <Show when={!modelsView() && state().settings.dialogue && panel.activationModes().some(mode => mode === "wake_word" || mode === "push_to_talk")}>
              <a class={styles.inlineLink} href="/settings/assistant?view=dialogue">{panel.t().dialoguePage}<Icon name="chevronRight" size={16} /></a>
            </Show>
            <Show when={!panel.builtinProvider() || panel.hasWakeRuntime()}>
              <WakeWordSettings catalogOnly={modelsView()} t={panel.t()} listening={state().settings.listening} sensitivity={state().settings.sensitivity}
                visible={active()?.id === "activation"} currentModel={state().wake_model} modelLoaded={state().model}
                hasCatalog={panel.hasWakeCatalog()}
                onModelInstalled={panel.refresh}
                changeSensitivity={sensitivity => panel.saveSettings({ ...state().settings, sensitivity }, { showError: false })}
                pending={pending() || (panel.builtinProvider() && !!state().active)} toggleListening={() => {
                  const settings = state().settings;
                  void panel.saveSettings({ ...settings, listening: !settings.listening });
                }} />
              <Show when={!modelsView() && active()?.id === "activation"}>
                <Show when={panel.hasWakeCatalog()}><a class={styles.inlineLink} href="/settings/activation?view=models">{panel.t().modelCatalog}<Icon name="chevronRight" size={16} /></a></Show>
                <WakeProbe />
              </Show>
            </Show>
            <div hidden={modelsView()}><MicrophoneGainForm t={panel.t()} snapshot={state()} pending={pending() || (panel.builtinProvider() && !!state().active)}
              showWakeGain={!panel.builtinProvider() || panel.hasWakeRuntime()} save={panel.saveSettings} />
            <a class={styles.inlineLink} href={settingsSectionPath("diagnostics")}>
              {panel.t().diagnostics}<Icon name="arrowRight" size={17} />
            </a></div>
          </>}</Show>}
          {section.id === "sound" && <Show when={active()?.id === "sound" && panel.snapshot()}>{state =>
            <SpeakerVolumeForm percent={state().speaker_volume} pending={pending()} busy={!!state().active} />
          }</Show>}
          {section.id === "assistant" && <Show when={panel.builtinProvider()} fallback={
            <Show when={assistantVisited() ? panel.snapshot() : undefined}>{state => <>
            <Show when={!dialogueView() && !stageView() && missingStage()}>{issue =>
              <gw-surface class="gw-card" tone="subtle">
                <StatusIndicator prominent tone="neutral">{panel.t().providerUnavailable}</StatusIndicator>
                <p>{panel.t().firstRun.selectHint}</p>
                <a class={styles.inlineLink} href={issue().href}>{issue().kind === "install" || issue().kind === "enable"
                  ? panel.t().plugins.title : panel.t().firstRun.select}</a>
              </gw-surface>
            }</Show>
            <div hidden={dialogueView()}><AssistantForm t={panel.t()} language={panel.language()} snapshot={state()}
              pending={pending()} error={panel.error()} save={panel.saveSettings} focusStage={focusStage()} onlyStage={stageView()} /></div>
            <div class={["gw-row", styles.providerLinks]} hidden={dialogueView() || !!stageView()}>
              <a class={styles.inlineLink} href="/settings/assistant?view=dialogue">{panel.t().dialoguePage}<Icon name="chevronRight" size={16} /></a>
              <For each={state().plugins.filter(plugin => plugin.status === "ready" && plugin.connection_settings)}>{plugin =>
                <a class={styles.inlineLink} href={pluginSettingsPath(plugin.id)}><Icon name="plugin" size={16} />{panel.t().firstRun.manageProviders} · {plugin.title[panel.language()]}</a>
              }</For>
              <a class={styles.inlineLink} href={setupPath}>{panel.assistantNeedsSetup()
                ? panel.setupDismissed() ? panel.t().firstRun.openWizard : panel.t().firstRun.resume
                : panel.t().now.testVoice}</a>
            </div>
            <div hidden={!dialogueView()}><SystemPromptForm t={panel.t()} systemPrompt={state().system_prompt}
              pending={pending()} save={panel.saveSystemPrompt} /></div>
            </>}</Show>
          }>
            <Show when={assistantVisited()}>
              <div hidden={dialogueView()}><BuiltinProviderForm />
                <a class={styles.inlineLink} href="/settings/assistant?view=dialogue">{panel.t().dialoguePage}<Icon name="chevronRight" size={16} /></a>
              </div>
              <Show when={panel.snapshot()}>{state =>
                <div hidden={!dialogueView()}><SystemPromptForm t={panel.t()} systemPrompt={state().system_prompt}
                  pending={pending()} save={panel.saveSystemPrompt} /></div>
              }</Show>
              <Show when={panel.pluginPackages() && panel.snapshot()}>{state =>
                <Show when={state().plugins.some(plugin => plugin.providers?.length > 0)
                  || Object.values(state().settings.assistant.pipeline).some(stage =>
                    typeof stage === "object" && stage.provider !== "builtin")}>
                  <div hidden={dialogueView()}><AssistantForm builtin t={panel.t()} language={panel.language()} snapshot={state()}
                    pending={pending()} error={panel.error()} save={panel.saveAssistant} focusStage={focusStage()} /></div>
                </Show>
              }</Show>
            </Show>
          </Show>}
          {section.id === "assistant" && <Show when={assistantVisited() && panel.snapshot()?.settings.languages}>
            <div hidden={!dialogueView()}><AssistantLanguagesForm t={panel.t()} language={panel.language()} settings={panel.snapshot()!.settings}
              pending={pending() || (panel.builtinProvider() && !!panel.snapshot()?.active && panel.snapshot()?.active?.stage !== "awaiting_speech")}
              save={panel.saveSettings} /></div>
          </Show>}
          {section.id === "assistant" && <Show when={assistantVisited() && panel.snapshot()?.settings.dialogue}>{dialogue =>
            <div hidden={!dialogueView()}><DialogueForm t={panel.t()} settings={panel.snapshot()!.settings} dialogue={dialogue()}
              activation={panel.activationModes()} save={panel.saveSettings} pending={pending()} /></div>
          }</Show>}
          {section.id === "home-server" && <Show when={active()?.id === "home-server"}><HomeServerPairing /></Show>}
          {section.id === "network" && <Show when={active()?.id === "network"}><WifiForm /></Show>}
          {section.id === "diagnostics" && <Show when={active()?.id === "diagnostics"}>
            <div class={styles.diagnostics}>
              <gw-surface class={styles.reportColumn}>
                <div class={styles.request}>
                  <Show when={panel.snapshot()}>{state =>
                    <LastVoiceRequest t={panel.t()} language={panel.language()} snapshot={state()} embedded={panel.builtinProvider()} />
                  }</Show>
                </div>
                <div class={styles.voiceTest}>
                  <Show when={panel.snapshot()}>{state => <Show when={panel.builtinProvider()} fallback={
                    <VoiceCheck t={panel.t()} language={panel.language()} snapshot={state()} reachable={panel.reachable()}
                      pending={panel.pending()} test={panel.testStation} />
                  }>
                    <EmbeddedVoiceDiagnostics t={panel.t()} language={panel.language()} snapshot={state()}
                      pending={pending()} test={panel.testStation} />
                  </Show>}</Show>
                  <Show when={!panel.builtinProvider() && panel.assistantNeedsSetup() && !panel.setupDismissed()}>
                    <a class={styles.inlineLink} href={setupPath}>{panel.t().firstRun.resume}</a>
                  </Show>
                </div>
              </gw-surface>
              <gw-surface class={styles.resourceColumn}>
                <div class={styles.resources}><SystemResources t={panel.t()} language={panel.language()} device={panel.device()} /></div>
                <ButtonLink class={styles.exportMetrics} href="/api/diagnostics/metrics" download="goodwin-diagnostics.json" variant="primary">
                  {panel.t().downloadDiagnostics}
                </ButtonLink>
              </gw-surface>
              <gw-surface class={styles.journal}>
                <DiagnosticLogs t={panel.t()} passwordProtected={panel.access()?.protected === true}
                  showKernel={!panel.builtinProvider()} />
              </gw-surface>
            </div>
          </Show>}
          {section.id === "panel" && <div class={styles.group}>
            <section aria-labelledby="panel-page-title" class={styles.access}>
              <Show when={active()?.id === "panel"}><PanelAccessControls /></Show>
            </section>
            <label class={styles.language}>
              {panel.t().language}
              <select value={panel.language()} onChange={event => panel.changeLanguage(event.currentTarget.value as Language)}>
                <option value="en">English</option><option value="ru">Русский</option>
              </select>
            </label>
          </div>}
          {section.id === "update" && <Show when={active()?.id === "update"}>
            <Show when={panel.builtinProvider()} fallback={
              <CoreUpdate t={panel.t()} passwordProtected={panel.access()?.protected === true} />
            }>
              <Show when={panel.access()?.protected} fallback={<p>{panel.t().errors.core_update_password_required}</p>}>
                <FirmwareUpdate />
              </Show>
            </Show>
          </Show>}
        </section>
      }</For>
      <Show when={active() && active()?.id !== "panel" && panel.error()}><p class={styles.error} role="alert">{errorLabel(panel.t(), panel.error())}</p></Show>
    </div>
  </>;
}
