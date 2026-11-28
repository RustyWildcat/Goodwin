# Gemini Live

Gemini Live is a native Goodwin voice provider for the [Gemini Developer API](https://ai.google.dev/gemini-api/docs/live). It sends 16 kHz microphone audio, plays streaming 24 kHz replies, and delegates function calls to Goodwin. Follow-up turns share a WebSocket conversation. When the user interrupts, the Station stops playback and the provider signals new activity to Gemini. Gemini controls how much of the interrupted reply stays in its conversation history.

1. Install a Goodwin build with native realtime provider support. Upload `gemini-live-linux-aarch64.tar.gz` in **Plugins** and enable **Gemini Live**.
2. In **Plugins → Gemini Live → Settings**, save a Gemini API key with Live API access. The plugin uses the Station proxy when VPN routing is enabled for this plugin.
3. In **Settings → Assistant**, choose **Realtime voice** and select **Gemini Live**. The suggested model is `gemini-3.8-live` and the voice is `Kore`. You can edit both.
4. Save and run the voice check. Text chat uses the assistant’s separate chat provider.
