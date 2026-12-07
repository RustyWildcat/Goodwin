# Goodwin on Yandex Station Mini 3

Install the service and connect a model provider to hear your first reply. For a fresh installation, keep your computer and Station on a trusted network while you set up panel access. For other Station models, see the [compatibility matrix](station-compatibility.md).

## Desktop installer

The Rust installer runs on Windows, Linux and macOS. It installs Goodwin on a prepared Yandex Station Mini 3 over network ADB with root access and support for the `/data/init.d` service directory. Download the installer for your operating system from [GitHub Releases](https://github.com/RustyWildcat/Goodwin/releases/latest). Install [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools) and put ADB on your `PATH`, or select the ADB executable under **Дополнительные настройки**.

1. Select a Station from the list. The installer starts an mDNS search for Mini 3 on launch. Click **Обновить** to search again or **Указать адрес вручную** to enter an IP address or hostname. Add an ADB port if it differs from 5555.
2. Click **Проверить подключение** to check ADB access and Station compatibility. Confirm the target and package source, then choose a wake word and model tier. The default keeps the current model on updates and downloads «Гудвин» Standard on a fresh installation.
3. Click **Установить Goodwin** or **Обновить Goodwin**. The installer verifies the Station package and any model download with SHA-256, starts the service and enables it at boot.
4. After a fresh installation, click **Настроить Goodwin** and choose how to access the panel. Use a password to install the provider add-on and check text and voice replies.

For local testing, open **Дополнительные настройки → Локальная сборка** and select an archive or a directory containing `goodwin-mini3-aarch64.tar.gz` or an extracted package. Build local packages with the `model-mini3` feature for `aarch64-unknown-linux-musl`. Both installers check the firmware's `common.deviceType` (`bergamot`), CPU architecture and binary profile before uploading files. If the directory contains `SHA256SUMS`, make sure it matches the local build. Click **Сбросить** in **Локальная сборка** to resume installing from GitHub.

Official Mini 3 binaries through v0.8.0 predate profile tags. The installer identifies them by their published release binary's SHA-256, including when installing from disk. Rebuild older custom binaries with the current Station build script.

Updates to the managed Station service reuse its data directory at `/data/opt/etc/goodwin` and keep its wake model selection by default, including models from older bundled releases. When there is room, the installer uploads and extracts the package in `/tmp`. If the startup check fails, it restores the previous version and restarts it if it was running.

### Mini 1 over USB

Connect a normally booted YNDX-0004 with a USB data cable. The desktop installer checks USB automatically while the Station picker is open. Select **Станция · USB** with the matching serial number. If it shows **USB Boot (1B8E:C003)**, boot the Station normally and keep the picker open. Installation requires a working USB ADB driver and an already enabled root ADB shell.

Select `goodwin-mini1-aarch64.tar.gz` under **Дополнительные настройки → Локальная сборка**. The installer verifies the firmware board and build profile, then opens the panel through a local ADB port forward. Keep USB connected while using this URL.

```sh
goodwin-installer list-usb
goodwin-installer install usb --package ./goodwin-mini1-aarch64.tar.gz --model goodwin-micro-int8
```

With multiple USB Stations, use the specific `usb:<serial>` printed by `list-usb`. Goodwin uses the existing data-service hook when present. On Mini 1 firmware with writable SysV init, Installer registers `/etc/init.d/S96goodwin` as a link to the installed service at `/data/init.d/S96goodwin`. A firmware replacement can remove this link. Running Installer again restores it and keeps the Station settings.

### Headless installation

Pass the address of a prepared Station to install or update Goodwin without opening a window.

```sh
goodwin-installer install station.local
goodwin-installer install 192.168.1.42:5555 --package ./goodwin-mini3-aarch64.tar.gz --model egor-micro
```

The default ADB port is 5555 and the default package is the latest stable release. Use `--package <path>` to select a local archive or build directory, `--adb <path>` to select an ADB executable, and `--model <id>` to select a model ID from the latest release's [metadata.json](https://github.com/RustyWildcat/Goodwin-wakeword/releases/latest/download/metadata.json). The default `keep` retains the model on updates and downloads `goodwin-standard` for a fresh installation. Put IPv6 addresses in brackets, as in `[fd00::42]:5555`.

The command writes progress and errors to stderr. On success it exits with status 0 and prints the panel URL to stdout. An installation failure returns status 1 and invalid arguments return status 2. On a fresh installation, the panel asks how you want to sign in.

For an offline installation, supply both `--package <path>` and `--model-dir <directory>`. Place the release's `metadata.json` and the selected model file in that directory. The installer checks the model runtime, size and SHA-256 before uploading it.

The regular installer supports both modes. To build it without desktop dependencies, run `cargo build --locked --release --no-default-features --manifest-path installer/Cargo.toml`.

### Update from the web panel

On a Station set up with the installer, sign in and open **Station → Goodwin update**. Check for updates, then select **Install and restart** when a newer stable release is available. The Station needs HTTPS access to GitHub to download and verify the package. If the update page is missing, use the installer to install a build with web update support first.

Goodwin checks that the panel starts after the restart and restores the previous executable if startup fails. Settings, plugins and the selected wake-word model are retained. The current chat clears when Goodwin restarts. Reload the panel when it reports that the update is complete.

## Manual installation

Copy the Linux binary to a writable, executable directory on a prepared Mini 3. Leave the Station's existing voice services running. Goodwin connects to `yio_audio` at `127.0.0.1:9850` and uses `aplay -D speakers`. Its configuration and model go in a separate data directory.

```sh
chmod +x ./goodwin
./goodwin setup ./goodwin-data
./goodwin serve ./goodwin-data 0.0.0.0:8787
```

Open the Station's address on port 8787 and choose whether to use a password. Install `openai-compatible-wasm32.tar.gz` from **Set up Goodwin**. Configure OpenRouter or another compatible API and check text and voice replies. Keep the panel on a trusted network. It uses plain HTTP, and the first visitor who completes setup chooses the access mode. To initialize a data directory with open access, run `goodwin setup ./goodwin-data open`.

On the Station, extract the package with `gzip -dc goodwin-mini3-aarch64.tar.gz | tar -xf -`. In the extracted directory, run `./start.sh` after initializing the data directory. Use `GOODWIN_PANEL_ADDRESS=0.0.0.0:8787` to open the panel to your trusted network and `GOODWIN_DATA_DIR` to reuse an existing data directory.

## Wi-Fi

### From the installer over ADB

Select the Station by its network address or USB serial, choose **Проверить подключение**, then **Сети Wi-Fi…**. This works independently of the Goodwin installation, including on Mini 1 with USB ADB. The installer locates the active supplicant configuration and checks whether it can update the file. Readable, write-protected files support viewing.

The list starts with the highest-priority network. Drag a network by its name or use the arrow buttons to reorder it. Choose **Добавить сеть** or **Изменить** to edit an open or WPA/WPA2 Personal profile. Leave the password field empty to retain the key for an existing secured SSID. Other security types support priority changes. Choose **Сохранить на Станции** to write the changes. If another process changed the configuration, reload the list before editing again.

The installer flushes the file and its replacement to storage, then reads the configuration back over ADB. It confirms the save only when the file revision and requested profiles match. Over USB, it requests a reload through the firmware's Wi-Fi control utility when available. Over network ADB, it keeps the current connection and applies the saved priorities on the next Wi-Fi restart or reboot. After a network change the Station may have a new IP address.

The headless commands accept the same target syntax. For example, use `goodwin-installer wifi-list usb` or `goodwin-installer wifi-add station.local Guest --open`. For a secured network, omit `--open` and pipe one password line to standard input.

### From the Goodwin panel

Open **Station → Wi-Fi** to see the network name and IPv4 address. If the firmware allows Goodwin to save networks, enter the new network name and password. Leave the password blank for an open network. The speaker saves the profile after it joins the network and obtains an address. If the attempt fails, reconnect to the previous network and reopen the panel to retry.

After a successful switch, join the new network on your phone or computer. Find the speaker in the router’s device list and open its new IP address with the same panel port (8787 by default). On firmware with `update_config=0`, use the speaker’s own Wi-Fi setup. [Yandex’s Mini 3 instructions](https://alice.yandex.ru/support/ru/station/settings/change-wifi-mini3) cover adding a network in Home with Alice.

## Voice and microphone settings

To enable or change voice activation, open **Station → Activation and microphone**. Choose a model and click **Download and switch**. The Station needs access to GitHub for the download. The new model takes effect without restarting the service and is saved for subsequent starts.

On a manual installation, you can also place a local LiveKit v2 Standard or Micro ONNX at `goodwin-data/goodwin.onnx` before starting Goodwin. Goodwin reads the managed selection first and uses the local model when no catalog model is selected. Set `GOODWIN_WAKE_MODEL` to use a different local file. Run `goodwin wake-runtimes` to list the runtimes compiled into the binary. Use `goodwin wake-check <model.onnx>` or `goodwin wake-check <model.tflite> <metadata.json>` to check loading, warm-up, and one inference step without the microphone. The Station build supports Micro INT8 TFLite and uses the catalog threshold at 50% sensitivity.

Say the wake word once to start a conversation. By default, you have eight seconds after each spoken answer to start your next question. Follow-ups use the recent exchanges in that voice conversation. If you stay quiet, Goodwin silently ends the conversation. In **Settings → Activation and microphone → Voice conversation**, change the wait time (1–60 seconds) or choose one request per wake word. Devices with a push-to-talk button also offer one request per button press. Panel microphone tests handle a single request. Numbered timer choices carry over to the next voice request. The current web conversation lives in memory and clears when you start a new chat or stop Goodwin.

The text chat and push-button Station test work without a wake model. In Settings you can pause background detection, change sensitivity, test the speaker and microphone, and see timings for the last request. Pausing detection leaves the button test available. Goodwin keeps transcripts in the current conversation and does not save recordings or diagnostic transcripts to disk.

**Settings → Microphone** lets you set separate input gains for wake word detection and speech recognition. The recognition field defaults to automatic gain. A fixed multiplier applies to the recording and its speech detection, including audio buffered before the wake word triggers. Gain changes take effect without restarting Goodwin. An active voice turn keeps its original settings.

Use **Settings → System prompt** to define Goodwin’s role, personality, and tone for both text and voice replies. Save the prompt to apply it to subsequent requests. Clear the field and save to restore the built-in instructions. Goodwin keeps the instructions for spoken output and voice plugin calls when a custom prompt is set.

## Diagnostics

System resources in Settings can download a diagnostic JSON snapshot. It contains process-local counts for full queues, wake inference failures, skipped capture frames and voice cancellations. The latency summaries report sample counts, bucket upper bounds for the median and 95th percentile, and the measured maximum. ESP32-S3 also reports write latency for NVS settings, WASM plugin data, wake model assets and OTA. The export has no recordings, conversations, credentials or journal entries.

## Environment variables

| Environment variable | Purpose | Default |
| --- | --- | --- |
| `GOODWIN_MICROPHONE` | Local `yio_audio` socket address | `127.0.0.1:9850` |
| `GOODWIN_MIC_GAIN` | Default wake word gain when the panel field is empty and input gain in automatic recognition mode | `4` |
| `GOODWIN_WAKE_MODEL` | Path to a local Standard or Micro ONNX when no catalog model is selected | `<data-dir>/goodwin.onnx` |
| `GOODWIN_APLAY` | ALSA playback program path | `aplay` |
| `GOODWIN_PLAYBACK_DEVICE` | ALSA playback device | `speakers` |

## Plugins

Open **Plugins → Catalog** to install an official plugin or add a community plugin by its public GitHub repository URL. Use **Plugins → Installed → Upload package** for a local `.tar.gz` archive. When the process reports readiness, its page, navigation and API become available. A failed update restores the previous version and its data. Removing a plugin also removes its saved data.

Enable or disable the password in **Settings → Panel**. Sessions issued after sign-in last 30 days. In open mode, anyone who can reach the panel can use all of its features without signing in.

Saved PBKDF2 passwords continue to work. After upgrading a Mini 3 with an Argon2 panel password, stop Goodwin, run `goodwin set-password <data-dir>`, then start it again. Managed installations use `/data/opt/etc/goodwin` as the data directory.

The Windows Station build produces `target/plugins/timers-wasm32.tar.gz` and `target/plugins/timers-linux-aarch64.tar.gz`. Upload Timers to create, list and cancel timers in the panel. Updating an existing Timers installation with the WASM package retains its saved timers. For voice commands, select an answer model that supports tool calling. Panel timers and their sounds run locally.

Upload `wake-dataset-wasm32.tar.gz` to collect and label Station recordings for wake-word training. Open **Wake-word dataset** in the panel and start collection. Listen to recordings, mark whether the wake word is present, and choose **Download labelled dataset**. See the [dataset plugin guide](../plugins/wake-dataset/) for the audio format and metadata.

For realtime voice, install [ElevenLabs Live](../plugins/elevenlabs-live/), [Gemini Live](../plugins/gemini-live/), [GPT Live](../plugins/gpt-live/), or [Qwen Omni Realtime](../plugins/qwen-omni-realtime/). Save the corresponding API key in the plugin settings, then choose **Realtime voice** and select the provider in **Settings → Assistant**.

The [OpenAI-compatible WASM provider](../plugins/openai-compatible/) supports multiple named connections, including OpenRouter and local inference servers such as KittenTTS. Add connections in the plugin's settings and select them by name for each stage of the assistant. The assistant settings hold the models and voice. On first installation, the plugin creates an OpenRouter connection. Configure its key on the plugin settings page.

See the [plugin development guide](../plugins/README.md) for the package format, process protocol, and UI kit.
