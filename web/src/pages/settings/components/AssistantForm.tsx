import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { assistantStagePath } from "../../../helpers/readiness";
import { Icon } from "../../../components/icons";
import { Field } from "../../../components/ui-kit/Field";
import { ChoicePicker } from "../../../components/ui-kit/ChoicePicker";
import gptLiveCatalog from "../../../../../plugins/gpt-live/catalog.json";
import { SaveActions } from "../../../components/ui-kit/SaveActions";
import type { Capability, ModelCatalog, PipelineStage, Snapshot, Settings } from "../../../helpers/api";
import { createCatalogList } from "../../../helpers/catalogs";
import { protectDraft } from "../../../helpers/drafts";
import type { Language, Words } from "../../../helpers/words";
import { isSettingsPath } from "../sections";
import { PipelineStageForm, type StageDraft } from "./PipelineStageForm";
import styles from "./AssistantForm.module.css";

const capabilities = ["transcription", "chat", "speech"] as const;

function draftStage(stage: PipelineStage): StageDraft {
  const { voice = "", speed, ...parameters } = stage.selection.parameters ?? {};
  return {
    provider: stage.provider, model: stage.selection.model ?? "", voice, speed,
    parameters,
  };
}

function realtimeDefaults(provider: string) {
  switch (provider) {
    case "elevenlabs-live": return { provider, model: "eleven_realtime_v1_mini", voice: "brian" };
    case "gemini-live": return { provider, model: "gemini-3.8-live", voice: "Kore" };
    case "qwen-omni-realtime": return { provider, model: "qwen3.8-omni-flash-realtime", voice: "Tina" };
    case "gpt-live": return { provider, model: gptLiveCatalog.models[0], voice: gptLiveCatalog.voices[0] };
    default: return { provider, model: "", voice: "" };
  }
}

function draftPipeline(settings: Settings) {
  const { pipeline } = settings.assistant;
  return {
    engine: settings.assistant.engine,
    realtime: settings.assistant.realtime ?? realtimeDefaults(""),
    transcription: draftStage(pipeline.transcription),
    chat: draftStage(pipeline.chat),
    speech: { ...draftStage(pipeline.speech), streaming: pipeline.speech_streaming ?? true },
  };
}

export function AssistantForm(props: {
  t: Words;
  language: Language;
  snapshot: Snapshot;
  pending: boolean;
  error: string;
  focusStage?: Capability;
  onlyStage?: Capability;
  builtin?: boolean;
  save: (settings: Settings) => Promise<boolean>;
}) {
  const savedSettings = createMemo(() => draftPipeline(props.snapshot.settings), {
    equals: (previous, next) => JSON.stringify(previous) === JSON.stringify(next),
  });
  const [draft, setDraft] = createSignal(savedSettings);
  const [saved, setSaved] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const dirty = createMemo(() => JSON.stringify(draft()) !== JSON.stringify(savedSettings()));
  const live = () => draft().engine === "realtime";
  const liveProviders = () => props.snapshot.plugins.filter(plugin => plugin.status === "ready" && plugin.realtime_voice);
  const liveModels = createCatalogList<ModelCatalog["models"][number], ModelCatalog>();
  const catalogRevision = createMemo(() => {
    if (!live() || props.onlyStage || draft().realtime.provider !== "gpt-live") return;
    const plugin = liveProviders().find(plugin => plugin.id === "gpt-live" && plugin.model_catalog);
    if (plugin) return JSON.stringify([plugin.id, plugin.revision, plugin.settings_revision]);
  });
  createEffect(catalogRevision, revision => liveModels.start(revision ? {
    route: "plugin-models/gpt-live/chat", result: "plugin-models/result", revision,
  } : undefined));
  const updateLive = (changes: Partial<NonNullable<Settings["assistant"]["realtime"]>>) => {
    setDraft(previous => ({ ...previous, realtime: { ...previous.realtime, ...changes } }));
    setSaved(false);
  };
  protectDraft(dirty, isSettingsPath);

  async function save() {
    if (props.pending || saving() || !dirty()) return;
    setSaved(false);
    const pipeline = { ...props.snapshot.settings.assistant.pipeline };
    for (const capability of capabilities) {
      const stage = draft()[capability];
      const parameters = { ...stage.parameters };
      if (capability === "speech") {
        if (stage.voice.trim()) parameters.voice = stage.voice.trim();
        if (stage.speed !== undefined) parameters.speed = stage.speed;
      }
      pipeline[capability] = {
        provider: stage.provider,
        selection: { model: stage.model.trim() || undefined, parameters },
      };
    }
    pipeline.speech_streaming = draft().speech.streaming !== false;
    const realtime = draft().realtime;
    const settings = { ...props.snapshot.settings, assistant: {
      engine: draft().engine, pipeline,
      ...(realtime.provider ? { realtime: { ...realtime, model: realtime.model.trim(), voice: realtime.voice.trim() } } : {}),
    } };
    setSaving(true);
    try {
      setSaved(await props.save(settings));
    } finally {
      setSaving(false);
    }
  }

  return <section aria-labelledby="assistant-title">
    <h2 id="assistant-title" hidden={!!props.onlyStage}>{props.t.modelsAndVoice}</h2>
    <form class={styles.form} onSubmit={event => { event.preventDefault(); void save(); }}>
      <Show when={!props.onlyStage}><Show when={!props.builtin} fallback={<p class={styles.note}>{props.t.pipeline}</p>}>
        <Field label={props.t.voiceEngine}>{control => <select {...control} value={draft().engine} disabled={props.pending || saving()}
          onChange={event => {
            const engine = event.currentTarget.value as Settings["assistant"]["engine"];
            setDraft(previous => {
              const provider = previous.realtime.provider || liveProviders()[0]?.id || "";
              return { ...previous, engine, realtime: previous.realtime.provider === provider ? previous.realtime : realtimeDefaults(provider) };
            });
            setSaved(false);
          }}>
          <option value="pipeline">{props.t.pipeline}</option>
          <option value="realtime">{props.t.realtimeVoice}</option>
        </select>}</Field>
      </Show></Show>
      <Show when={live() && !props.onlyStage}>
        <fieldset class={styles.stageFields} disabled={props.pending || saving()}>
          <Field label={props.t.modelProvider} hint={props.t.realtimeConnection}>{control =>
            <select {...control} required value={draft().realtime.provider} onChange={e => updateLive(realtimeDefaults(e.currentTarget.value))}>
              <option value="">{props.t.selectLiveConnection}</option>
              <For each={liveProviders()}>{plugin => <option value={plugin.id}>{plugin.title[props.language]}</option>}</For>
            </select>}</Field>
          <For each={["model", "voice"] as const}>{field => {
            const label = () => field === "model" ? props.t.modelName : props.t.voice;
            const value = () => draft().realtime[field];
            const edit = (value: string) => updateLive({ [field]: value });
            const choices = () => field === "voice" ? gptLiveCatalog.voices
              : liveModels.catalog()?.models.map(model => model.id) ?? gptLiveCatalog.models;
            const [manual, setManual] = createSignal(false);
            return <><Field label={label()}>{control => <Show when={draft().realtime.provider === "gpt-live"} fallback={
              <input {...control} required maxlength={128} value={value()} onInput={e => edit(e.currentTarget.value)} />
            }>
              <ChoicePicker {...control} t={props.t} title={label()} value={value()} disabled={props.pending || saving()}
                options={(value() && !choices().includes(value()) ? [value(), ...choices()] : choices()).map(id => ({ value: id, label: id }))}
                action={{ value: "", label: props.t.enterLiveId, queryLabel: props.t.now.useId }}
                onSelect={(id, query) => {
                  setManual(!id);
                  if (id) edit(id);
                  else if (query && query.length <= 128) edit(query);
                }} />
            </Show>}</Field>
              <Show when={draft().realtime.provider === "gpt-live" && manual()}>
                <Field label={field === "model" ? props.t.modelId : props.t.voiceId}>{control =>
                  <input {...control} required maxlength={128} value={value()} onInput={e => edit(e.currentTarget.value)} />
                }</Field>
              </Show></>;
          }}</For>
        </fieldset>
        <p class={styles.note}>{props.t.liveTextChat}</p>
      </Show>
      <fieldset class={styles.stages} disabled={props.pending || saving()} aria-labelledby="assistant-title">
        <For each={props.onlyStage ? [props.onlyStage] : live() ? ["chat"] as const : capabilities}>{capability =>
          <Show when={props.builtin || props.onlyStage || draft().engine !== savedSettings().engine} fallback={
            <a class={styles.stageLink} href={assistantStagePath(capability)}>
              <span><strong>{props.t.stageTitles[capability]}</strong><small>{draft()[capability].model || props.t.defaultModel}</small></span>
              <Icon name="chevronRight" size={18} />
            </a>
          }><PipelineStageForm capability={capability} draft={draft()[capability]} plugins={props.snapshot.plugins}
            builtin={props.builtin}
            t={props.t} language={props.language}
            focusOnOpen={props.focusStage === capability}
            change={changes => {
              setDraft(previous => ({ ...previous, [capability]: { ...previous[capability], ...changes } }));
              setSaved(false);
            }} /></Show>
        }</For>
      </fieldset>
      <SaveActions onCancel={() => { setDraft(savedSettings()); setSaved(false); }}
        labels={props.t} dirty={dirty()} saving={saving()} saved={saved() && !props.error}
        disabled={props.pending || !dirty()} />
    </form>
  </section>;
}
