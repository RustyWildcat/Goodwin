import { PageHeader } from "../../components/PageHeader";
import { usePanel } from "../../helpers/panel";
import { createChatFilter, MiniChat } from "./MiniChat";
import { ChatOptions } from "./components/ChatOptions";
import styles from "./NowPage.module.css";

export function ChatPage() {
  const panel = usePanel();
  const filter = createChatFilter();
  return <>
    <PageHeader title={panel.t().stationChat} context={{ href: "/", label: panel.deviceLabel(), profile: true }} showRequestStatus={false} showMicrophone={false}>
      <ChatOptions class={styles.filterOptions} title={panel.t().now.systemMessages} label={panel.t().now.systemMessages}
        checked={filter.visible()} onChange={filter.change} />
    </PageHeader>
    <div class={["gw-page", styles.chatPage]}>
      <MiniChat standalone filter={filter} />
    </div>
  </>;
}
