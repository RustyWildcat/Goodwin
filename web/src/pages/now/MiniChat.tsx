import { createSignal, Show } from "solid-js";
import { Button, ButtonLink } from "../../components/ui-kit/Button";
import { ConfirmDialog } from "../../components/ui-kit/ConfirmDialog";
import { Switch } from "../../components/ui-kit/Switch";
import { Icon } from "../../components/icons";
import { usePanel } from "../../helpers/panel";
import { assistantPath, setupPath } from "../../helpers/readiness";
import { ChatOptions } from "./components/ChatOptions";
import { Conversation } from "./components/Conversation";
import styles from "./NowPage.module.css";

export function createChatFilter() {
  const preferenceKey = "goodwin-chat-system-messages";
  const [showSystem, setShowSystem] = createSignal(localStorage.getItem(preferenceKey) !== "false");
  function change(show: boolean) {
    setShowSystem(show);
    try { localStorage.setItem(preferenceKey, String(show)); } catch { /* Keep the current preference in memory. */ }
  }
  return { visible: showSystem, change };
}

export function MiniChat(props: { standalone?: boolean; filter?: ReturnType<typeof createChatFilter> }) {
  const panel = usePanel();
  const filter = props.filter ?? createChatFilter();
  const [confirming, setConfirming] = createSignal(false);
  const disabled = () => panel.busy() || !panel.reachable();
  const hasHistory = () => Boolean(panel.snapshot()?.messages.length || panel.snapshot()?.system_events?.length);
  const clearButton = () => <Show when={hasHistory()}>
    <Button type="button" variant="quiet" title={panel.t().clearChat} disabled={disabled()} onClick={() => setConfirming(true)}>
      <Icon name="trash" size={17} />{panel.t().clearChat}
    </Button>
  </Show>;

  return <section id="conversation" data-standalone={props.standalone ? "" : undefined} class={styles.conversation} aria-labelledby="conversation-title">
    <header class={styles.chatHeader}>
      <h2 id="conversation-title"><Show when={props.standalone} fallback={<a href="/chat"><Icon name="chat" size={19} />{panel.t().stationChat}<Icon name="chevronRight" size={16} /></a>}>{panel.t().chatHistory}</Show></h2>
      <div class={styles.chatTools}>
        <Switch density="compact" label={panel.t().now.systemMessages} checked={filter.visible()} onChange={filter.change} />
        {clearButton()}
      </div>
      <Show when={!props.standalone}>
        <ChatOptions class={styles.compactChatTools} title={panel.t().chatOptions} label={panel.t().now.systemMessages}
          checked={filter.visible()} onChange={filter.change}>
          {clearButton()}
        </ChatOptions>
      </Show>
    </header>
    <Conversation t={panel.t()} showSystem={filter.visible()} snapshot={panel.snapshot()} draftReply={panel.chatDraft()} reachable={panel.reachable()} disabled={disabled()}
      draft={panel.draftMessage()} editDraft={panel.setDraftMessage} wakeReady={panel.wakeReady()} setupRequired={Boolean(panel.stageIssue("chat"))}
      setupHref={panel.builtinProvider() ? assistantPath : setupPath} error={panel.error()} send={panel.send} />
    <Show when={!props.standalone}><div class={styles.chatDestinations}>
      <ButtonLink variant="primary" href="/chat">{panel.t().now.openChat}</ButtonLink>
      <ButtonLink href="/station">{panel.t().profiles.manageSpeaker}</ButtonLink>
    </div></Show>
    <ConfirmDialog open={confirming()} title={panel.t().clearChat} description={panel.t().clearChatDescription}
      cancel={panel.t().cancel} confirm={panel.t().clearChat} disabled={disabled() || !hasHistory()}
      onCancel={() => setConfirming(false)} onConfirm={() => {
        setConfirming(false);
        void panel.clearChat();
      }} />
  </section>;
}
