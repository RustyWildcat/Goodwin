import { createSignal, Show } from "solid-js";
import { Button } from "../../components/ui-kit/Button";
import { Field } from "../../components/ui-kit/Field";
import { InlineError } from "../../components/ui-kit/Feedback";
import { api, ApiError } from "../../helpers/api";
import { usePanel } from "../../helpers/panel";
import { errorLabel } from "../../helpers/words";
import styles from "./ServerHomes.module.css";

export function HomeChat(props: { home: string }) {
  const { t } = usePanel();
  const [draft, setDraft] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [reply, setReply] = createSignal<{ question: string; text: string }>();

  async function send(event: SubmitEvent) {
    event.preventDefault();
    const question = draft().trim();
    if (busy() || !question) return;
    setBusy(true);
    setError("");
    try {
      const { text } = await api<{ text: string }>(`homes/${props.home}/chat`, "POST", { text: question }, 185_000);
      setReply({ question, text });
      setDraft("");
    } catch (reason) {
      setError(reason instanceof ApiError ? reason.code : "internal");
    } finally {
      setBusy(false);
    }
  }

  return <section aria-label={t().homeControl.homeChat}>
    <div aria-live="polite" class={styles.reply}>
      <Show when={reply()}>{turn => <>
        <gw-message from="user"><span slot="author">{t().you}</span>{turn().question}</gw-message>
        <gw-message from="assistant"><span slot="author">{t().homeControl.homeAssistant}</span>{turn().text}</gw-message>
      </>}</Show>
    </div>
    <Show when={error()}><InlineError>{errorLabel(t(), error())}</InlineError></Show>
    <form class={styles.compose} onSubmit={send}>
      <Field label={t().homeControl.message} hint={t().homeControl.lastExchange}>{attrs => <textarea {...attrs} value={draft()} rows={2} placeholder={t().homeControl.messageHint} maxlength={2000}
        readonly={busy()} onInput={e => setDraft(e.currentTarget.value)} />}</Field>
      <Button variant="primary" type="submit" disabled={busy() || !draft().trim()}>{busy() ? t().sendingMessage : t().send}</Button>
    </form>
  </section>;
}
