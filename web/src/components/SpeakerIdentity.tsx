import { Show } from "solid-js";
import { usePanel } from "../helpers/panel";
import styles from "./SpeakerIdentity.module.css";

export function SpeakerIdentity(props: { showStatus?: boolean; name?: string; location?: string }) {
  const panel = usePanel();
  return <gw-surface tone="selected" class={styles.identity}>
    <div><gw-text kind="caption" data-goodwin-profile-context={props.location ? undefined : ""}>{props.location ?? panel.t().station}</gw-text>
      <h2>{props.name ?? panel.deviceLabel()}</h2>
      <Show when={props.showStatus}><p role="status">{panel.status()}</p></Show>
    </div>
    <gw-amplitude aria-hidden="true" />
  </gw-surface>;
}
