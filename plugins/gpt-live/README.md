# GPT Live

GPT Live is a WASM voice provider for the OpenAI Realtime API. Goodwin opens the WebSocket and supplies its credentials. The plugin manages the conversation. Goodwin supplies microphone audio, plays replies and runs authorized plugin tools. Each conversation can span multiple turns and voice interruptions.

1. Install a Goodwin build with WASM WebSocket support. In **Plugins**, upload `gpt-live-wasm32.tar.gz` and enable GPT Live.
2. Open **Plugins → GPT Live → Settings** and save an OpenAI API key with Realtime access. VPN routing uses the plugin's own switch.
3. In **Settings → Assistant**, choose **Realtime voice**, select **GPT Live** as the provider and set the model and voice. The initial values are `gpt-realtime` and `marin`.
4. Run the voice check. During a reply, speak to interrupt it and continue on the same connection. Follow-up listening after a completed reply follows the Station's dialogue settings.

GPT Live works independently of the OpenAI-compatible package. Text chat still uses the selected chat provider. When upgrading from the earlier built-in GPT Live implementation, enter the API key in GPT Live settings and select the new provider. Existing cascade connections retain their own keys and assignments.

The Station build script produces `target/plugins/gpt-live-wasm32.tar.gz` alongside the other WASM packages.
