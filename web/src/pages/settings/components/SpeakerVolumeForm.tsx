import { createMemo, createSignal, Show } from "solid-js";
import { Button } from "../../../components/ui-kit/Button";
import { StatusIndicator } from "../../../components/ui-kit/Feedback";
import { SaveActions } from "../../../components/ui-kit/SaveActions";
import { api, ApiError } from "../../../helpers/api";
import { protectDraft } from "../../../helpers/drafts";
import { usePanel } from "../../../helpers/panel";
import { errorLabel } from "../../../helpers/words";
import { settingsSectionPath } from "../sections";
import styles from "./SpeakerVolumeForm.module.css";

export function SpeakerVolumeForm(props: { percent: number; pending: boolean; busy: boolean }) {
  const panel = usePanel();
  const [draft, setDraft] = createSignal<number>();
  const [saved, setSaved] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const [testing, setTesting] = createSignal(false);
  const [tested, setTested] = createSignal(false);
  const [error, setError] = createSignal("");
  const percent = () => draft() ?? props.percent;
  const formatter = createMemo(() => new Intl.NumberFormat(panel.language(), { style: "percent" }));
  const formattedVolume = () => formatter().format(percent() / 100);
  const dirty = () => percent() !== props.percent;
  protectDraft(dirty, path => path.replace(/\/$/, "") === settingsSectionPath("sound"));

  async function save() {
    if (saving() || !dirty()) return;
    setSaving(true);
    try {
      if (await panel.saveSpeakerVolume(percent())) {
        setDraft(undefined);
        setSaved(true);
      }
    } finally { setSaving(false); }
  }

  async function testSpeaker() {
    if (testing() || dirty() || props.pending || props.busy) return;
    setTesting(true); setTested(false);
    setError("");
    try { await api("test/speaker", "POST"); setTested(true); }
    catch (error) { setError(error instanceof ApiError ? error.code : "playback"); }
    finally { setTesting(false); }
  }

  return <div class={styles.controls}>
    <form class="gw-stack" onSubmit={event => { event.preventDefault(); void save(); }}>
      <gw-surface tone="card" class={styles.volume}>
        <label for="speaker-volume"><gw-text id="speaker-volume-label" kind="caption">{panel.t().speakerVolume}</gw-text>
          <strong><output for="speaker-volume">{formattedVolume()}</output></strong></label>
        <gw-slider><input id="speaker-volume" type="range" min="0" max="100" step="1" value={percent()}
          aria-labelledby="speaker-volume-label" aria-valuetext={formattedVolume()} disabled={props.pending}
          onInput={event => { setDraft(event.currentTarget.valueAsNumber); setSaved(false); setTested(false); }} /></gw-slider>
      </gw-surface>
      <Show when={dirty() || saving()}><SaveActions onCancel={() => { setDraft(undefined); setSaved(false); setError(""); }}
        labels={panel.t()} dirty={dirty()} saved={false} saving={saving()}
        disabled={!dirty() || props.pending} /></Show>
      <Show when={saved()}><span role="status">{panel.t().saved}</span></Show>
    </form>
    <Button type="button" variant="primary" onClick={() => void testSpeaker()} disabled={testing() || dirty() || props.pending || props.busy}>
      {testing() ? panel.t().testTonePending : panel.t().testSpeaker}
    </Button>
    <Show when={tested() || props.busy}><div role="status"><StatusIndicator tone={props.busy ? "pending" : "success"}>
      {props.busy ? panel.t().errors.busy : panel.t().testToneAccepted}
    </StatusIndicator></div></Show>
    <Show when={error()}><p role="alert">{errorLabel(panel.t(), error())}</p></Show>
  </div>;
}
