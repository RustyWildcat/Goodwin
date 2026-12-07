**English** · [Русский](README.ru.md)

# ![Goodwin — a voice assistant for smart speakers](guides/images/cover-en.webp)

[![Latest release](guides/images/release-en.svg)](https://github.com/RustyWildcat/Goodwin/releases/latest)
[![MIT license](guides/images/mit.svg)](LICENSE)

Goodwin is an open-source voice assistant for the **Yandex Station Mini 3** and for speakers you build with an **ESP32-S3**. The speaker detects its wake word locally and answers out loud using the models you choose. The default wake word is “Гудвин” (Goodwin). On the Mini 3, Alice still answers to her own name. Experimental builds are available for the Mini 3 Pro, the first-generation Station Mini (YNDX-0004) and Lite and both clock variants of the Lite 2 and Mini 2. [Check compatibility with your Station](guides/station-compatibility.md)

Ask why sunsets look red on Earth, then follow up with **“What about on Mars?”** Goodwin remembers the earlier exchange, so you can keep talking without repeating the wake word.

## Try Goodwin

- **On your phone** — Select a speaker or home server in Companion to open its web panel and plugin pages inside the app. [Download Goodwin Companion for Android (ARM64 APK)](https://github.com/RustyWildcat/Goodwin/releases/latest/download/goodwin-companion-android-arm64.apk) · [Build from source](companion/README.md)
- **On a Mini 3** — You'll need a prepared Station with root access over network ADB. Run the installer from Windows, Linux or macOS, then set a panel password and connect a provider. [Set up your Station](guides/mini-3.md#desktop-installer)
- **On an ESP32-S3** — Build a speaker with an N16R8 board, an I²S microphone and an amplifier. Activate it by voice or with a push-to-talk button. [Wiring and firmware](firmware/esp32s3/README.md)
- **On your computer** — Start the web panel on localhost to explore the interface or develop a plugin. [Run the panel locally](guides/development.md#run-the-panel-on-your-computer)

The panel opens on **Now**, where the chat shows recent spoken and written exchanges. Expand a **System** message to inspect stage durations, plugin actions and errors for that request. The **System messages** switch hides these rows and remembers your choice in this browser. You can type a follow-up or correct and repeat the last voice command. Active timers and Spotify playback take priority in the card grid. Pin a plugin to the menu from its actions in **Plugins**.

Open **Plugins → Catalog** to install an official plugin or add a community plugin by pasting its public GitHub repository URL. Each speaker keeps its own catalog sources. In **Installed**, choose **Check for updates** and select the plugins you want to update.

## Choose your models and voice

![Speech recognition → Language model → Speech synthesis](guides/images/voice-en.webp)

Under **Assistant languages** in the panel, choose the language you speak and the language Goodwin uses for voice and chat replies. Both default to Russian. For example, you can ask in English and get an answer in French if your models and chosen voice support those languages. To change the wake word itself, select or train a different wake-word model. [Wake-word guide](guides/wake-words.md)

In the Mini 3 panel, you can use a home server to transcribe your question, ask a model on OpenRouter for the answer and have KittenTTS read it aloud. Each stage has its own connection and model. Set a voice and speaking rate, or use a system prompt to give Goodwin a role and tone of its own. You can also type to the same chat model in your browser. [Configure providers](plugins/openai-compatible/README.md)

For a spoken conversation on Mini 3, install [ElevenLabs Live](plugins/elevenlabs-live/), [Gemini Live](plugins/gemini-live/), [GPT Live](plugins/gpt-live/), or [Qwen Omni Realtime](plugins/qwen-omni-realtime/). You can interrupt Goodwin mid-reply and continue the same conversation without repeating the wake word.

<details>
<summary>See these model settings in the Mini 3 panel</summary>

![Mini 3 panel with speech recognition and synthesis on a home server and answers from OpenRouter](guides/images/assistant-en.png)

</details>

## Build on Goodwin

Use the Rust SDK to connect a new model provider, give the assistant a tool it can call or add a page to the panel. You can collect and label audio for a new wake word with the [Wake-word dataset plugin](plugins/wake-dataset/README.md). For an example of a plugin that exposes voice commands, see [Timers](plugins/timers/).

[Plugin SDK and examples](plugins/README.md) · [Wake-word training](guides/wake-words.md) · [Build and test](guides/development.md)

[Release notes](CHANGELOG.md)
