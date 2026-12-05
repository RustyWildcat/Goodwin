# Build and develop Goodwin

Run the commands below from the repository root.

## Run the panel on your computer

Install Rust, Node.js 22.12+ or 24 LTS, and npm.

```sh
npm ci --prefix web
npm run build --prefix web
cargo build --locked --release
```

The build compresses the panel with gzip and embeds it in the binary. When a Mini 3 cannot reach the provider or hears only the wake word, it plays a local recording for Russian replies and a short tone for other reply languages.

Start Goodwin on the loopback address.

```sh
cargo run --locked --release -- setup goodwin-data
cargo run --locked --release -- serve goodwin-data
```

The panel opens at `http://127.0.0.1:8787`. To edit the panel with live reload, leave Goodwin running there and start `npm run dev --prefix web` in another terminal.

To try a text conversation, install a provider package for your host and configure a connection in the panel. The [OpenAI-compatible provider guide](../plugins/openai-compatible/README.md) includes packaging instructions for a native Windows build. The [plugin SDK guide](../plugins/README.md#wasm-plugins) covers WASM support on Linux.

## Update the Goodwin logo

The panel and browser tab use [the shared SVG](../web/src/assets/goodwin.svg) directly. After editing it, regenerate the installer icons and both README banners with the commands below. The banners use the illustration in `guides/images/speaker.webp` and the English and Russian text in the export script. Commit the updated exports alongside their sources.

```sh
python -m pip install resvg-py Pillow
python scripts/export-logo.py
```

## Build targets

Goodwin also has a standalone [ESP32-S3 N16R8 build](../firmware/esp32s3/README.md).
It supports local «Гудвин» activation, push-to-talk, Wi-Fi setup and firmware updates from the panel.
The Cargo target selects the platform backend. The build features
`model-lite`, `model-lite2`, `model-lite2nc`, `model-mini1`, `model-mini2`, `model-mini2nc`, `model-mini3`, `model-mini3pro` and `model-esp32s3-generic` select the model and its drivers.
Desktop builds default to the `native` profile with the default playback device
and no hardware indicators. ESP-IDF defaults to `esp32s3-generic`.
The shared panel reads the device, indicators and compiled wake runtimes from
`/api/capabilities`. The Mini 3 build scripts select `model-mini3` explicitly.

| Build | Target | Wake runtimes | Providers and add-ons | Audio and panel |
| --- | --- | --- | --- | --- |
| Mini (1st gen, YNDX-0004) | `aarch64-unknown-linux-musl` with `model-mini1,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone and LinkPlay ALSA playback |
| Mini 2 with clock | `aarch64-unknown-linux-musl` with `model-mini2,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone, default ALSA route, ring and clock |
| Mini 2 without clock | Same target with `model-mini2nc,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone, speakers ALSA route, ring |
| Lite (1st gen) | Same target with `model-lite,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone, default ALSA route, three-pixel ring |
| Lite 2 with clock | Same target with `model-lite2,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone, speakers ALSA route, three-pixel ring and 36-segment clock |
| Lite 2 without clock | Same target with `model-lite2nc,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone, speakers ALSA route, three-pixel ring |
| Mini 3 release | `aarch64-unknown-linux-musl` with `model-mini3,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone, ALSA playback, logo and clock indicators, panel events |
| Mini 3 Pro | Same target with `model-mini3pro,wake-tflite,wasm-plugins` | Standard and Micro ONNX, Micro INT8 TFLite | Native ARM64 and WASM | YIO microphone, speakers ALSA route, 16-pixel ring, six-pixel logo and segment clock |
| Mini 3 without TFLite | Same target, omit `wake-tflite` | Standard and Micro ONNX | Native ARM64, WASM with `wasm-plugins` | Same Station hardware and panel |
| Mini 3 INT8-only | Same target, `--no-default-features --features model-mini3,wake-tflite,wasm-plugins` | Micro INT8 TFLite | Native ARM64 and WASM | Same Station hardware and panel |
| Native development | Linux x86-64 and Windows builds | Standard and Micro ONNX by default, optional Micro INT8 on Linux x86-64 | WASM is supported on Linux with `wasm-plugins` | Panel and test fixtures for Station audio |
| ESP32-S3 N16R8 | `xtensa-esp32s3-espidf`, default firmware script | Bundled microWakeWord and LiveKit Micro INT8 catalog | WASM or built-in providers | I²S, push-to-talk, Wi-Fi setup, panel polling, OTA |
| ESP32-S3 button-only | Same target with `--button-only` | None | WASM or built-in providers | Same ESP hardware and panel, activation by button |
| ESP32-S3 without plug-ins | Same target with `--no-plugins`, optionally with `--button-only` | microWakeWord and LiveKit Micro INT8 with the default firmware, none with `--button-only` | Built-in provider | Same ESP hardware and panel |

Use `--emulator` with the ESP32-S3 build script for ESP-EMU. Its local
provider fixture and OTA image tag are specific to the emulator.
The [desktop installer](mini-3.md#desktop-installer) is built separately and deploys
the Mini 3 package.

## Build for Mini 3

Building the Station's INT8 wake-word runtime requires Git, Python 3, CMake 3.23 or newer, Ninja, and Zig. With `wasm-plugins`, Cargo fetches and builds the pinned WAMR Fast interpreter. This also requires Git, CMake 3.23 or newer, and Ninja. Use Zig when cross-compiling for the Station. On Windows, the Station build script also builds and packages the WASM and native plugins.

```powershell
rustup target add aarch64-unknown-linux-musl wasm32-unknown-unknown
.\scripts\build-station.ps1
```

Choose `mini1` for the first-generation Mini (YNDX-0004), `mini3pro` for Mini 3 Pro (`pickle`) and `lite` for the first-generation Lite. Choose `lite2` or `mini2` for models with a clock and `lite2nc` or `mini2nc` for their clockless variants. On Windows run `./scripts/build-station.ps1 -StationProfile <profile>` followed by `python scripts/package-station.py --profile <profile>`. The archive is `target/goodwin-<profile>-aarch64.tar.gz`. On Linux select the corresponding `model-<profile>` Cargo feature and pass the profile to the packager. Package each profile before building another in the same target directory.

The Windows script uses Bash from Git for Windows to build the same WASM packages as the Linux release. It reuses installed panel dependencies while the Node.js version, platform, and npm lockfiles match. It also reuses the built panel while its inputs and generated files match. Pass `-CleanWebDependencies` to reinstall the dependencies and rebuild the panel.

On Linux, use [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) with Zig.

```sh
rustup target add aarch64-unknown-linux-musl wasm32-unknown-unknown
python3 scripts/build-wake-tflite.py --target aarch64-musl
bash scripts/build-wasm-plugins.sh
cargo zigbuild --locked --release --features model-mini3,wake-tflite,wasm-plugins --target aarch64-unknown-linux-musl
```

The Station binary is `target/aarch64-unknown-linux-musl/release/goodwin`. The native binary runs the panel on a development computer. The live microphone and playback tests require a Station or an audio test fixture.

Run `python scripts/package-station.py` to package the ARM64 binary and launcher in `target/goodwin-mini3-aarch64.tar.gz`. Model assets and their license and notice are distributed in the [Goodwin-wakeword releases](https://github.com/RustyWildcat/Goodwin-wakeword/releases).

See the [native runtime notes](../native/README.md) for dependency pins, FFI ownership, and checks with AddressSanitizer and UndefinedBehaviorSanitizer.

### Build the Mini 3 INT8-only package

After building the panel and native runtime prerequisites above, build and package the INT8-only binary with cargo-zigbuild.

```sh
cargo zigbuild --locked --release --no-default-features --features model-mini3,wake-tflite,wasm-plugins \
  --target aarch64-unknown-linux-musl --target-dir target/mini3-int8 \
  --config 'profile.release.package.goodwin.strip="symbols"'
python3 scripts/package-station.py \
  --binary target/mini3-int8/aarch64-unknown-linux-musl/release/goodwin \
  --output target/goodwin-mini3-int8-aarch64.tar.gz
```

The installer defaults to `goodwin-micro-int8` for a fresh installation from this local package. For an existing installation, switch to a Micro INT8 model in the panel before upgrading, or pass `--model goodwin-micro-int8` to the installer with the INT8-only package. A Station with an ONNX model still selected will reject the upgrade during its preflight check.

## Build the desktop installer

Build and launch the desktop installer from the repository root.

```sh
cargo run --locked --manifest-path installer/Cargo.toml --release
```

The installer is a separate Rust project and builds without the Goodwin web panel or ARM cross-compiler. On Linux it uses OpenGL with Wayland or X11, and the native folder picker uses the desktop portal.

## Check the voice pipeline with a recording

Use a data directory with configured provider plugins and supply a WAV recording in the speech recognition language selected in the panel. The CLI uses the same recognition and reply languages as the speaker. Stop the Goodwin service before running the CLI against its data directory.

```sh
goodwin wav question.wav answer.wav goodwin-data
```

This checks the three configured pipeline stages and saves the spoken answer as WAV. To exercise GPT Live and its microphone stream, run the voice check in the Station panel. If you omit the data directory, Goodwin uses `GOODWIN_DATA_DIR` or `goodwin-data`.

## Local verification

### Run a Mini 3 scenario in KUYASE

Use Python 3.12+, a prepared KUYASE `.ext4` system image and the dependencies for your x86-64 host. Keep private dumps and images outside the checkout. Allow temporary disk space for a full copy of the image.

| Host | QEMU (`qemu-system-aarch64`) | KUYASE 1.5.0 archive |
| --- | --- | --- |
| Linux | 10.2.1 (`qemu-system-arm` and `ipxe-qemu` on Ubuntu 26.04) | [kuyase-headless-linux64.tar.gz](https://github.com/vypivshiy/kuyase/releases/download/1.5.0/kuyase-headless-linux64.tar.gz) |
| Windows | 11.1.0 | [kuyase-headless-win64.zip](https://github.com/vypivshiy/kuyase/releases/download/1.5.0/kuyase-headless-win64.zip) |

Place the unopened archive in `target/kuyase-1.5.0/` or pass its path with `--package`. The runner checks its SHA-256 and the QEMU version before booting. Put QEMU on `PATH` or use its default Windows install directory. On Windows, install `pywin32` into the Python environment that runs the command (`python -m pip install pywin32==311`). Host scenarios also need Android SDK Platform-Tools 34+ (`adb`) on `PATH`.

From the repository root, run a host command after the guest is ready. This example prints `qemu-bergamot`.

```sh
python scripts/test-kuyase.py --image /path/to/bergamot-system.ext4 -- adb shell hostname
```

Omit the command after the image path for a boot check using KUYASE's built-in ADB client. Use `--board <canonical-slug>` with a prepared image for another board. Each boot uses a temporary image copy in snapshot mode. Host commands inherit `ANDROID_SERIAL` for the guest, `ADB_SERVER_SOCKET` for the private ADB server and `GOODWIN_BRIDGE_PORT` for the loopback hardware bridge. They run from the caller's working directory.

The runner returns the host command's exit code. The boot and scenario timeouts default to 180 and 300 seconds. Override them with `--boot-timeout` and `--scenario-timeout` before the command. A timeout returns 124. To exercise success, failure and timeout cleanup with the same image, run `python scripts/test_kuyase_lifecycle.py --image /path/to/bergamot-system.ext4`.

#### Test the packaged Station in CI

The **KUYASE Station** workflow builds the current checkout and runs the headless installer against the selected Lite, Lite 2, Mini 1, Mini 2, Mini 3 or Mini 3 Pro guest. It checks the panel's hardware capabilities, sets a password, installs the OpenAI-compatible provider and saves the assistant settings. It checks those settings after an update with the current wake model and again after restarting the service. A manual voice request records a fixed multitone burst from the virtual microphone. The local provider checks the recorded waveform and returns a two-tone reply. The test listens for 750 Hz followed by 1250 Hz on the guest's stereo ALSA loopback through the hardware bridge. On Mini 2 it also checks all six ring pixels during listening and after the reply. The clock variant starts with a 12:34 test pattern and must restore it at the end. On Lite and Lite 2 it checks all three ring pixels during listening and playback, then verifies that their original brightness and firmware triggers return. On the clock-equipped Lite 2 it also checks restoration of all 36 segments, including the separator and upper strokes. On Mini 3 Pro the test reads both framebuffers during listening and playback, then verifies that each restores its own pattern and that all 32 clock segments return to 12:34. On Lite, Lite 2, Mini 2 and Mini 3 Pro, muting from the panel must close capture and unmuting must reconnect it.

Use a Windows x64 self-hosted runner with the `kuyase` label, PowerShell 7, the Mini 3 build toolchain above, and the Windows emulator dependencies. Set the following GitHub Actions repository variables to absolute paths outside the checkout.

| Variable | Value on the runner |
| --- | --- |
| `KUYASE_IMAGE_DIR` | Directory containing `<board>-system.ext4` for the selected board. Use a clean test image with the prepared Station's executable `/etc/init.d/S95data-services` and no existing Goodwin installation or personal data. |
| `KUYASE_PACKAGE` | Path to the pinned Windows headless KUYASE archive. |
| `KUYASE_MODEL_DIR` | Directory containing `metadata.json` and `goodwin-micro-int8.tflite` from the same Goodwin-wakeword release (tested with v0.4.1). |

Select `bergamot`, `pickle`, `yandexmini2`, `yandexmini2nc`, `yandexmicro`, `plum` or `plumnc` under **Actions → KUYASE Station → Run workflow**. Set `KUYASE_CI_ENABLED=true` to also test the default `bergamot` image on pushes to `master`. A missing image fails preflight with exit 66. Installation and audio failures fail the job. Download the `kuyase-<board>-*` artifact for the last stage, the installer output, guest serial log and Goodwin journal. Successful runs also include the observed input duration, provider calls and detected reply frequencies in `voice.json`.

To run the same check locally after building the installer, Station archive and WASM provider, pass a new or empty artifacts directory. On Windows, append `.exe` to the installer path.

```sh
python scripts/test-kuyase.py --board bergamot --image /path/to/bergamot-system.ext4 \
  --artifacts target/kuyase-results --scenario-timeout 420 \
  -- python scripts/test_kuyase_goodwin.py --installer installer/target/release/goodwin-installer \
  --station target/goodwin-mini3-aarch64.tar.gz --plugin target/plugins/openai-compatible-wasm32.tar.gz \
  --model-dir /path/to/wakeword-release
```

### Profile Rust allocations

Build with `--features hotpath-alloc` to collect allocation counts and bytes by function and thread. On Windows, `.\scripts\build-station.ps1 -ProfileAllocations` enables the feature in the Station build. For the Linux Station build, use `--features model-mini3,wake-tflite,wasm-plugins,hotpath-alloc`.

Run a short profile and stop Goodwin normally to write the report.

```sh
HOTPATH_METRICS_SERVER_OFF=1 HOTPATH_OUTPUT_FORMAT=json-pretty \
  HOTPATH_OUTPUT_PATH=goodwin-profile.json ./goodwin serve ./goodwin-data
```

For live monitoring, leave the metrics server enabled and run `hotpath console`. The server listens on loopback port 6770. For a Station connected through ADB, forward that port with `adb forward tcp:6770 tcp:6770`. Compare allocation traffic with Linux RSS or PSS to account for native TFLite allocations, mapped executable pages, and allocator overhead. [Hotpath memory profiling](https://hotpath.rs/memory_profiling)

### Run checks

```sh
npm run build --prefix web
cargo test --locked --workspace
```

The tests emulate a Station microphone and provider transport on loopback and capture the generated audio without playing it.

On Linux x86-64, build the optional wake runtime and WASM fixtures to test both against the native host.

```sh
python scripts/build-wake-tflite.py
bash scripts/build-wasm-plugins.sh
cargo test --locked --workspace --features goodwin/wake-tflite,goodwin/wasm-plugins
```

The panel embeds [Inter](https://rsms.me/inter/) under the [SIL Open Font License](../web/Inter-OFL.txt).

## Publish a release

Set the release version in the Goodwin and installer Cargo manifests and lockfiles. Add an entry headed `## [<version>] - YYYY-MM-DD` to `CHANGELOG.md` with English and Russian notes. Push the commit, then push a `v<version>` tag on it. The `Verify` workflow covers workspace tests, Station runtimes, the deployment script and the Windows installer on pull requests. The release workflow builds every Station profile, the plugins, VPN workers, desktop installers and the Companion APK for Android ARM64. It sets the APK version from the Goodwin Cargo manifest, tests the Linux and macOS desktop installers, and publishes the verified packages and `SHA256SUMS` with the matching changelog entry.

Before the first tagged release with Companion, set the repository Actions secret `ANDROID_SIGNING_KEYSTORE` to the base64-encoded PKCS#12 keystore containing one private key. Set `ANDROID_SIGNING_PASSWORD` to the password for the keystore and key. Back up the keystore and reuse it for future releases so Android can upgrade existing installations.

To check a release build before tagging, run `gh workflow run release.yml --ref <branch>`. Download the resulting `release-assets` workflow artifact and run `sha256sum -c SHA256SUMS` inside it. A branch run signs Companion with a temporary test key and ends after artifact verification. To publish from an existing version tag, run `gh workflow run release.yml --ref v<version>`.
