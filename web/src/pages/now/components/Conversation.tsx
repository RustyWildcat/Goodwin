import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { Icon } from "../../../components/icons";
import { Button } from "../../../components/ui-kit/Button";
import { InlineError, StatusIndicator } from "../../../components/ui-kit/Feedback";
import type { Message, Snapshot, SystemMessage } from "../../../helpers/api";
import { SystemEvent } from "../SystemEvent";
import { errorLabel, type Words } from "../../../helpers/words";
import { EmptyConversation } from "./EmptyConversation";
import styles from "./Conversation.module.css";

function ThreadMessage(props: { entry: Message; t: Words; progress?: string; streaming: boolean; voice?: boolean }) {
  return <gw-message class={styles.message} from={props.entry.role} aria-busy={props.streaming ? "true" : "false"}>
    <span slot="author">{props.entry.role === "assistant" ? "Goodwin" : props.voice ? props.t.voiceAuthor : props.t.you}</span>
    <p data-streaming={props.streaming ? "true" : undefined}>{props.entry.text}<Show when={props.streaming}><gw-caret aria-hidden="true" /></Show></p>
    <Show when={props.progress || props.entry.error}>
      <div slot="feedback" class={styles.messageFeedback}>
        <Show when={props.progress}><StatusIndicator tone="pending">{props.progress}</StatusIndicator></Show>
        <Show when={props.entry.error}>
          {code => <InlineError announce={false}>{errorLabel(props.t, code())}</InlineError>}
        </Show>
      </div>
    </Show>
  </gw-message>;
}

export function Conversation(props: {
  t: Words; showSystem: boolean; snapshot?: Snapshot; draftReply?: Message; reachable: boolean; disabled: boolean; error: string;
  draft: string; editDraft: (text: string) => void; wakeReady: boolean; setupRequired: boolean; setupHref: string;
  send: (text: string) => Promise<boolean>;
}) {
  const [sending, setSending] = createSignal(false);
  const [unread, setUnread] = createSignal(false);
  let scroll!: HTMLDivElement;
  let composer!: HTMLTextAreaElement;
  let following = true;
  const messages = createMemo(() => {
    const history: (Message | SystemMessage)[] = [...props.snapshot?.messages ?? [], ...props.snapshot?.system_events ?? []];
    const reply = props.draftReply;
    if (reply && !history.some(entry => entry.id === reply.id)) history.push(reply);
    return history.sort((a, b) => a.id - b.id);
  });
  const lastVisible = createMemo(() => {
    const rows = messages();
    for (let i = rows.length - 1; i >= 0; i--) {
      const row = rows[i];
      if (props.showSystem || "role" in row || row.transcript) return row;
    }
  });
  const lastId = createMemo(() => lastVisible()?.id);
  const lastError = createMemo(() => lastVisible()?.error);
  const request = () => props.snapshot?.active?.source === "chat" ? props.snapshot.active : undefined;
  const progress = createMemo(() => {
    const stage = request()?.stage;
    return stage && !props.draftReply ? props.t.stages[stage] : undefined;
  });
  const awaitingMessage = () => request()?.message_id === undefined;

  function followLatest() {
    following = true;
    setUnread(false);
    scroll.scrollTop = scroll.scrollHeight;
  }

  function trackScroll() {
    following = scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop <= 64;
    if (following) setUnread(false);
  }

  createEffect(() => [lastId(), lastError(), props.draftReply?.text.length, progress(), sending(), props.showSystem] as const, ([id, error, length], previous) => {
    if (id === undefined) {
      following = true;
      setUnread(false);
    }
    const updated = id !== undefined && props.showSystem === previous?.[5] && (id !== previous?.[0] || Boolean(error && error !== previous?.[1])
      || (length !== undefined && length !== previous?.[2]));
    if (!following) {
      if (updated) setUnread(true);
      return;
    }
    const frame = requestAnimationFrame(() => {
      if (!scroll.isConnected) return;
      if (following) followLatest();
      else if (updated) setUnread(true);
    });
    return () => cancelAnimationFrame(frame);
  });

  async function send() {
    const text = props.draft.trim();
    if (!text || props.disabled || props.setupRequired || sending()) return;
    setSending(true);
    try {
      if (await props.send(text) && props.draft.trim() === text) props.editDraft("");
    } finally {
      setSending(false);
    }
  }

  return <section class={styles.chat} aria-label={props.t.chat}>
    <div class={styles.threadArea}>
      <div class={styles.threadScroll} ref={scroll} tabindex={0} onScroll={trackScroll}>
        <div class={styles.thread} role="log" aria-label={props.t.chatHistory} aria-relevant="additions">
          <Show when={!lastVisible() && !props.snapshot}>
            <p class={styles.emptyChat} role="status">{props.reachable ? props.t.connecting : props.t.disconnected}</p>
          </Show>
          <Show when={!lastVisible() && props.snapshot}><EmptyConversation t={props.t} snapshot={props.snapshot}
            showExamples={Boolean(props.snapshot) && !props.disabled && !props.setupRequired && !props.draft}
            choose={text => { props.editDraft(text); composer.focus(); }}
            wakeReady={props.wakeReady} setupRequired={props.setupRequired && Boolean(props.snapshot) && props.reachable} /></Show>
            <For each={messages()} keyed={entry => entry.id}>{entry => {
              const message = () => { const item = entry(); return "role" in item ? item : undefined; };
              const event = () => entry() as SystemMessage;
              return <Show when={message()} fallback={<>
                <Show when={event().transcript}>{text => <ThreadMessage t={props.t} streaming={false} voice
                  entry={{ id: event().id, role: "user", text: text() }} />}</Show>
                <SystemEvent event={event()} showDetails={props.showSystem} />
              </>}>{item =>
                <ThreadMessage entry={item()} t={props.t} streaming={props.draftReply?.id === item().id}
                  progress={request()?.message_id === item().id ? progress() : undefined} />
              }</Show>;
            }}</For>
        </div>
      </div>
      <Show when={unread()}>
        <Button class={styles.jump} type="button" onClick={() => {
          followLatest();
          scroll.focus({ preventScroll: true });
        }}>{props.t.jumpToLatest}</Button>
      </Show>
    </div>
    <div class={styles.composeArea}>
      <div class={styles.composeFeedback} role="status">
        <Show when={awaitingMessage() && (progress() || (sending() && props.t.sendingMessage))}>
          {status => <StatusIndicator tone="pending">{status()}</StatusIndicator>}
        </Show>
      </div>
      <Show when={props.error}>
        <div class={styles.composeFeedback}><InlineError>{errorLabel(props.t, props.error)}</InlineError></div>
      </Show>
      <Show when={props.setupRequired && props.snapshot && props.reachable}>
        <div class={[styles.composeFeedback, styles.setupHint]} id="chat-setup-hint">
          <a href={props.setupHref}>{props.t.firstRun.resume}</a>
        </div>
      </Show>
      <form class={styles.compose} onSubmit={(event) => { event.preventDefault(); void send(); }}>
        <textarea ref={composer} rows={1} maxlength={2000} placeholder={props.t.homeControl.message} value={props.draft}
          aria-label={props.t.homeControl.message}
          aria-describedby={props.setupRequired && props.snapshot && props.reachable ? "chat-setup-hint" : undefined}
          onInput={(event) => props.editDraft(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey && !event.isComposing) { event.preventDefault(); void send(); }
          }} />
        <Button type="submit" variant="primary" class={styles.send} aria-busy={sending() ? "true" : "false"}
          aria-label={props.t.send} title={props.t.send}
          disabled={props.disabled || props.setupRequired || sending() || !props.draft.trim()}>
          <Show when={!sending()}><Icon name="send" size={20} /></Show>
        </Button>
      </form>
    </div>
  </section>;
}
