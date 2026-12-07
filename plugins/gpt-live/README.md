# GPT Live

GPT Live is a WASM voice provider for the OpenAI Realtime API. Goodwin opens the WebSocket and supplies its credentials. The plugin manages the conversation. Goodwin supplies microphone audio, plays replies and runs authorized plugin tools. Each conversation can span multiple turns and voice interruptions.

1. Install a Goodwin build with WASM WebSocket support. In **Plugins**, upload `gpt-live-wasm32.tar.gz` and enable GPT Live.
2. Open **Plugins → GPT Live → Settings** and save an OpenAI API key with Realtime access. VPN routing uses the plugin's own switch.
3. In **Settings → Assistant**, choose **Realtime voice**, select **GPT Live**, then choose the model and voice. The panel offers built-in voices and filters its model list against the OpenAI project catalog when available. It also accepts a custom ID.
4. Run the voice check. During a reply, speak to interrupt it and continue on the same connection. Follow-up listening after a completed reply follows the Station's dialogue settings.

To use the same provider in panel chat, choose **GPT Live** for the chat stage and select a model. Text requests use a Realtime WebSocket and return text, with conversation history and plugin tool calls. The voice and text selections are independent.

The Station build script produces `target/plugins/gpt-live-wasm32.tar.gz` alongside the other WASM packages.
