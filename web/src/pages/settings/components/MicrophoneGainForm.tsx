import { createMemo, createSignal, Show } from "solid-js";
import { SaveActions } from "../../../components/ui-kit/SaveActions";
import { InlineError } from "../../../components/ui-kit/Feedback";
import type { Settings, Snapshot } from "../../../helpers/api";
import { protectDraft } from "../../../helpers/drafts";
import type { Words } from "../../../helpers/words";
import { isSettingsPath } from "../sections";
import styles from "./MicrophoneGainForm.module.css";

export function MicrophoneGainForm(props: {
  t: Words;
  snapshot: Snapshot;
  pending: boolean;
  showWakeGain: boolean;
  save: (settings: Settings) => Promise<boolean>;
}) {
  const wakeGain = createMemo(() => props.snapshot.settings.wake_gain);
  const transcriptionGain = createMemo(() => props.snapshot.settings.transcription_gain);
  const [saved, setSaved] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  const [edited, setEdited] = createSignal({ wake_gain: false, transcription_gain: false });
  const dirty = () => edited().wake_gain || edited().transcription_gain;
  let form!: HTMLFormElement;
  protectDraft(dirty, isSettingsPath);

  function clearStatus() {
    setSaved(false);
    setFailed(false);
  }

  function edit(field: keyof ReturnType<typeof edited>, input: HTMLInputElement) {
    const saved = props.snapshot.settings[field];
    const value = input.value === "" ? null : input.valueAsNumber;
    setEdited(previous => ({ ...previous, [field]: input.validity.badInput || value !== saved }));
    clearStatus();
  }

  function cancel() {
    for (const field of ["wake_gain", "transcription_gain"] as const) {
      const input = form.elements.namedItem(field);
      if (input instanceof HTMLInputElement) input.value = String(props.snapshot.settings[field] ?? "");
    }
    setEdited({ wake_gain: false, transcription_gain: false });
    clearStatus();
  }

  async function save(event: SubmitEvent & { currentTarget: HTMLFormElement }) {
    event.preventDefault();
    if (props.pending) return;
    clearStatus();
    const fields = new FormData(event.currentTarget);
    const gain = (name: string) => {
      const value = fields.get(name);
      return typeof value === "string" && value !== "" ? Number(value) : null;
    };
    setSaving(true);
    try {
      const ok = await props.save({
        ...props.snapshot.settings,
        wake_gain: props.showWakeGain ? gain("wake_gain") : props.snapshot.settings.wake_gain,
        transcription_gain: gain("transcription_gain"),
      });
      if (ok) setEdited({ wake_gain: false, transcription_gain: false });
      setSaved(ok);
      setFailed(!ok);
    } finally { setSaving(false); }
  }

  return <section aria-labelledby="microphone-settings-title">
    <h2 id="microphone-settings-title">{props.t.audioInput}</h2>
    <form ref={form} class={styles.form} onSubmit={event => void save(event)}>
      <fieldset class={styles.gains} disabled={props.pending}>
        <Show when={props.showWakeGain}><label class={styles.field}>
          {props.t.wakeGain}
          <input type="number" inputmode="decimal" name="wake_gain" min={0.1} max={64} step="any"
            value={wakeGain() ?? ""} placeholder={String(props.snapshot.default_microphone_gain)}
            aria-describedby="wake-gain-hint" onInput={event => edit("wake_gain", event.currentTarget)} />
          <span id="wake-gain-hint" class={styles.hint}>{props.t.defaultGainHint}</span>
        </label></Show>
        <label class={styles.field}>
          {props.t.transcriptionGain}
          <input type="number" inputmode="decimal" name="transcription_gain" min={0.1} max={64} step="any"
            value={transcriptionGain() ?? ""} placeholder={props.t.automaticGain}
            aria-describedby="transcription-gain-hint" onInput={event => edit("transcription_gain", event.currentTarget)} />
          <span id="transcription-gain-hint" class={styles.hint}>{props.t.automaticGainHint}</span>
        </label>
      </fieldset>
      <SaveActions labels={props.t} onCancel={cancel} dirty={dirty()} saved={saved()} saving={saving()} disabled={props.pending || !dirty()} />
      <Show when={failed()}><InlineError>{props.t.errors.save_failed}</InlineError></Show>
    </form>
  </section>;
}
