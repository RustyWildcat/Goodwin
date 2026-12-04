import type { ParentProps } from "solid-js";
import { Icon } from "../../../components/icons";
import { Switch } from "../../../components/ui-kit/Switch";
import styles from "../NowPage.module.css";

export function ChatOptions(props: ParentProps<{
  class?: string;
  title: string;
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}>) {
  let options!: HTMLDetailsElement;
  let trigger!: HTMLElement;

  return <details class={[styles.chatOptions, props.class]} ref={options} onKeyDown={event => {
    if (event.key === "Escape" && options.open) {
      event.preventDefault();
      options.open = false;
      trigger.focus();
    }
  }} onFocusOut={event => {
    const next = event.relatedTarget;
    if (next instanceof HTMLElement && (options.contains(next) || next.closest("dialog[open]"))) return;
    options.open = false;
  }}>
    <summary class="gw-button" data-variant="icon" ref={trigger} aria-label={props.title} title={props.title}>
      <Icon name="settings" size={18} />
    </summary>
    <div class={styles.chatOptionsPanel}>
      <Switch density="compact" label={props.label} checked={props.checked} onChange={props.onChange} />
      {props.children}
    </div>
  </details>;
}
