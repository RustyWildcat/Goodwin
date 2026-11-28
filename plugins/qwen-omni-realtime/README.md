# Qwen Omni Realtime

This native Mini 3 plugin connects Goodwin to Alibaba Cloud Model Studio over WebSocket. It sends mono 16 kHz microphone audio, streams 24 kHz speech to the speaker, and returns transcripts to Goodwin. Qwen can call enabled Goodwin tools and continue the conversation with their results.

1. Upload `qwen-omni-realtime-linux-aarch64.tar.gz` in **Plugins** and enable **Qwen Omni Realtime**.
2. Open the plugin settings. Enter your Model Studio Workspace domain (for example, `ws-xxx.ap-southeast-1.maas.aliyuncs.com`) and the DashScope API key for that Workspace and region. The plugin uses the Station proxy when VPN routing is enabled for it.
3. In **Settings → Assistant**, choose **Realtime voice** and **Qwen Omni Realtime**. The suggested model is `qwen3.8-omni-flash-realtime` and its voice is `Tina`. Select a model enabled for your Workspace.
4. Save, then start a voice check and speak into the Station microphone. Follow-up questions use the same connection. Speaking over a reply stops local playback and cancels ongoing generation. Model Studio can retain generated audio in the conversation even if playback stopped early.

Use the microphone to correct a voice request. The Omni Realtime API accepts audio input and tool results. Panel text chat uses the assistant's separate chat provider.

Alibaba documents the Workspace endpoints, session setup and event formats in its [WebSocket guide](https://www.alibabacloud.com/help/en/model-studio/omni-realtime-websocket-access) and [client event reference](https://www.alibabacloud.com/help/en/model-studio/client-events).
