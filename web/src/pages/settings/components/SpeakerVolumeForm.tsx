import { createSignal, Show } from "solid-js";
import { Button } from "../../../components/ui-kit/Button";
import { SaveActions } from "../../../components/ui-kit/SaveActions";
import { api, ApiError } from "../../../helpers/api";
import { protectDraft } from "../../../helpers/drafts";
import { usePanel } from "../../../helpers/panel";
import { errorLabel } from "../../../helpers/words";
import { settingsSectionPath } from "../sections";

export function SpeakerVolumeForm(props: { percent: number; pending: boolean; busy: boolean }) {
  const panel = usePanel();
  const [draft, setDraft] = createSignal<number>();
  const [saved, setSaved] = createSignal(false);
  const [testing, setTesting] = createSignal(false);
  const [error, setError] = createSignal("");
  const percent = () => draft() ?? props.percent;
  const dirty = () => percent() !== props.percent;
  protectDraft(dirty, path => path.replace(/\/$/, "") === settingsSectionPath("sound"));

  async function save() {
    if (await panel.saveSpeakerVolume(percent())) {
      setDraft(undefined);
      setSaved(true);
    }
  }

  async function testSpeaker() {
    setTesting(true);
    setError("");
    try { await api("test/speaker", "POST"); }
    catch (error) { setError(error instanceof ApiError ? error.code : "playback"); }
    finally { setTesting(false); }
  }

  return <div class="gw-stack">
    <form class="gw-stack" onSubmit={event => { event.preventDefault(); void save(); }}>
      <label for="speaker-volume">{panel.t().speakerVolume} · {percent()}%</label>
      <input id="speaker-volume" type="range" min="0" max="100" step="1" value={percent()}
        aria-valuetext={`${percent()}%`} disabled={props.pending}
        onInput={event => { setDraft(event.currentTarget.valueAsNumber); setSaved(false); }} />
      <SaveActions labels={panel.t()} dirty={dirty()} saved={saved()} saving={props.pending && dirty()}
        disabled={!dirty() || props.pending} />
    </form>
    <div class="gw-row">
      <Button type="button" onClick={() => void testSpeaker()} disabled={testing() || dirty() || props.pending || props.busy}>
        {panel.t().testSpeaker}
      </Button>
    </div>
    <Show when={error()}><p role="alert">{errorLabel(panel.t(), error())}</p></Show>
  </div>;
}
