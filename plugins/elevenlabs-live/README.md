# ElevenLabs Live

ElevenLabs Live connects Goodwin on Mini 3 to the ElevenLabs Realtime WebSocket. Goodwin streams microphone audio, plays the reply as it arrives and can run enabled plugin tools during the conversation. Follow-up questions use the same connection.

1. Upload `elevenlabs-live-linux-aarch64.tar.gz` in **Plugins** and enable **ElevenLabs Live**.
2. Save your ElevenLabs API key in **Plugins → ElevenLabs Live → Settings**. To route the connection through the Station proxy, enable VPN routing for this plugin.
3. In **Settings → Assistant**, choose **Realtime voice → ElevenLabs Live** and save. The suggested model is `eleven_realtime_v1_mini` and the voice is `brian`. You can also enter `eleven_realtime_v1_max` or choose another ElevenLabs voice.
4. Run the voice check on the setup page, then ask a question on the Station. Text chat uses the chat provider configured in Goodwin.

The model and voice are selected directly in Goodwin. See the [ElevenLabs Realtime guide](https://elevenlabs.io/docs/eleven-agents/guides/openai-realtime-compatibility).
