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

  return <section><h2>{t().chat}</h2>
    <div aria-live="polite" class={styles.reply}>
      <Show when={reply()}>{turn => <article><strong>{turn().question}</strong><p>{turn().text}</p></article>}</Show>
    </div>
    <form class={styles.form} onSubmit={send}>
      <Field label={t().draft}>{attrs => <textarea {...attrs} value={draft()} rows={2} maxlength={2000}
        readonly={busy()} onInput={e => setDraft(e.currentTarget.value)} />}</Field>
      <Button type="submit" disabled={busy() || !draft().trim()}>{busy() ? t().sendingMessage : t().send}</Button>
    </form>
    <Show when={error()}><InlineError>{errorLabel(t(), error())}</InlineError></Show>
  </section>;
}
