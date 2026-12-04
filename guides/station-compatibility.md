# Yandex Station compatibility

Choose the archive listed for your board below. Installation requires a prepared Station reporting `aarch64` with the service hook `/etc/init.d/S95data-services`. Mini 1 also supports a writable SysV `/etc/init.d`. The installer checks the firmware board ID, kernel architecture and the profile embedded in the binary.

The Lite, Lite 2, Mini 1, Mini 2 and Mini 3 Pro packages are experimental. Pass the matching archive or a directory of Station archives to the current installer with `--package`. Use this installer to migrate a clockless Mini 2 from the earlier combined experimental build. [Build instructions](development.md#build-for-mini-3) · [Headless installation](mini-3.md#headless-installation) · [Package catalog](../shared/station-profiles.json)

## Goodwin compatibility by model

The Mini 1 results use a local Goodwin 0.9.0 build. The other results use local Goodwin 0.8.0 builds and KUYASE 1.5.0 on 2–3 December 2026. All tested guests booted Linux 6.6.60 AArch64. The vendor kernel column gives the release and architecture found in each firmware image. The BusyBox column gives the architecture of that user-space executable.

| Model | KUYASE board | Goodwin package | Vendor kernel | BusyBox | Goodwin in KUYASE | Goodwin on hardware |
| --- | --- | --- | --- | --- | --- | --- |
| Mini 3 | `bergamot` | `goodwin-mini3-aarch64.tar.gz` | 4.9.113 AArch64 | ARM32 | Install, update, restart, voice | Service, panel, manual request and indicator readback |
| Mini 2 with clock | `yandexmini2` | `goodwin-mini2-aarch64.tar.gz` | 4.9.68 AArch64 | ARM32 | Install, update, restart, voice, mute, ring and clock | Untested |
| Mini 2 without clock | `yandexmini2nc` | `goodwin-mini2nc-aarch64.tar.gz` | 4.9.68 AArch64 | ARM32 | Install, update, restart, voice, mute and ring | Untested |
| Lite (1st gen) | `yandexmicro` | `goodwin-lite-aarch64.tar.gz` | 4.9.68 AArch64 | ARM32 | Install, update, restart, voice, mute and ring | Untested |
| Lite 2 with clock | `plum` | `goodwin-lite2-aarch64.tar.gz` | 4.9.113 AArch64 | ARM32 | Install, update, restart, voice, mute, ring and 36-segment clock | Untested |
| Lite 2 without clock | `plumnc` | `goodwin-lite2nc-aarch64.tar.gz` | 4.9.113 AArch64 | ARM32 | Install, update, restart, voice, mute and ring | Untested |
| Mini 3 Pro | `pickle` | `goodwin-mini3pro-aarch64.tar.gz` | 5.4.283 AArch64 | AArch64 | Install, update, restart, voice, mute, ring, logo and clock | Untested |
| Mini (1st gen, YNDX-0004) | `yandexmini` | `goodwin-mini1-aarch64.tar.gz` | 4.9.68 AArch64 | ARM32 | Install, update, restart and voice | USB ADB, firmware audio route (digital silence) |
| Station 2 | `station2` | None | 4.9.68 AArch64 | ARM32 | Panel only | Untested |
| Midi | `cucumber` | None | 5.4.180 AArch64 | ARM32 | Panel only | Untested |
| Station 3 | `orion` | None | 5.4.180 AArch64 | AArch64 | Panel only | Untested |
| Street | `mango` | None | 5.15.137 ARM32 | ARM32 | Panel only | Untested. The stock kernel cannot run the AArch64 binary. |
| Yandex Smart Hub | `saturn` | None | Unknown | Unknown | No test image | Untested |

Two pairs of images share the same firmware `common.deviceType`. Both Mini 2 models report `yandexmini_2` and both Lite 2 models report `plum`. The installer and panel updater confirm the family's ring and use the presence of clock LEDs to select its matching package. Station 2 reports `yandexmidi`. The table uses KUYASE's distinct board identifiers for the clock and clockless variants.

- **Mini 1.** On physical firmware `1.376.4.28.4868624675.20261118`, the YIO socket listened on port 9850 and the LinkPlay `aplay` accepted stereo PCM through the firmware's default route. A prepared KUYASE guest completed a manual request through local STT, LLM and TTS, capturing an 800 ms burst and playing 750 Hz followed by 1250 Hz. Physical wake-word detection and audible replies remain unverified. The firmware owns the SN3236 ring and gestures. [Install Mini 1 over USB](mini-3.md#mini-1-over-usb)
- **Mini 3 Pro in KUYASE.** The installer rejected the Mini 3 archive and selected the Mini 3 Pro package from a shared directory for install and update (executable SHA-256 prefix `174ece9346ee`). After a service restart, both panel languages showed the Mini 3 Pro, ring, logo and clock. A manual request delivered a 960 ms burst to local STT. The LLM and TTS stages completed, and the guest played 750 Hz followed by 1250 Hz. All 16 ring pixels and six logo pixels lit during listening and dimmed during playback. Each framebuffer then returned to its own seeded pattern and all 32 clock segments returned to 12:34. The panel microphone switch closed and reopened capture. Goodwin uses the panel for manual activation and mute. The firmware handles the enclosure controls. Physical controls, wake-word activation, microphone pickup, audible playback and visible indicators still need a hardware check.
- **Lite 2 in KUYASE.** Each guest rejected the other model's archive. The installer selected the matching package from a shared directory for install and update. The Russian and English diagnostics pages showed the correct model and indicators after a service restart. Both guests completed a manual request through local STT, LLM and TTS, played 750 Hz followed by 1250 Hz on the guest loopback, and suspended and resumed capture when muted and unmuted from the panel. All three ring pixels lit during listening, dimmed during playback and returned to their original brightness and firmware triggers. On `plum`, all 36 clock segments returned to the seeded 12:34 frame, including the separator and upper strokes. Its test image exposes distinct digits as `clock-a1` through `clock-a4`. On `plumnc`, diagnostics showed only the ring. Wake-word activation, physical controls, audible playback and visible indicators remain untested on either physical model.
- **Lite in KUYASE.** The installer selected the Lite package from a directory of Station archives for both installation and update (Goodwin 0.8.0, executable SHA-256 prefix `e318cb64b95b`). After a service restart the panel still reported `lite` and a ring. A manual voice request reached the local STT, LLM and TTS provider and played 750 Hz followed by 1250 Hz on the guest loopback. All three pixels lit during listening, dimmed during playback and returned to their original brightness and firmware triggers. Muting from the panel closed microphone capture and unmuting reconnected it. Wake-word activation, physical controls, audible playback and visible lights remain untested on hardware.
- **Mini 2 in KUYASE.** Both prepared guest images ran Goodwin 0.8.0 (executable SHA-256 prefixes `74e313734f63` with clock and `02826202b322` without clock). Each guest rejected the other model’s archive, then the headless installer selected its matching package from a shared directory for installation and update. Settings and the hardware profile survived a service restart. A manual request delivered microphone audio to the local STT, LLM and TTS fixture and produced 750 Hz and 1250 Hz on the guest playback loopback. All six ring pixels lit during listening and returned to their prior brightness and firmware triggers after the reply. The clock model also restored all 32 segments of a 12:34 test frame. The clockless model reported only the ring. On both guests, muting the microphone from the panel closed capture, and unmuting reconnected it. Wake-word activation and physical controls, sound and lights still need hardware checks.
- **Mini 3 in KUYASE.** The headless installer installed and updated the package. Settings survived the service restart. A manual request delivered an 840 ms microphone burst to the local provider, traversed STT, LLM and TTS, and produced the expected 750 Hz and 1250 Hz tones in order on the guest playback loopback. The executable SHA-256 prefixes were `9b4234fb1ab1` for the original matrix run and `c6c5268d29a1` for the later run with the separate Mini 3 profile. [Reproduce the voice test](development.md#run-a-mini-3-scenario-in-kuyase)
- **Panel only.** The Mini 3 binary started manually on the guest with a temporary data directory. Its first-run endpoint (`GET /api/access`) answered. The installer stopped at preflight because these images lacked the prepared service hook. Voice, mute and indicator operation remain untested on these boards.
- **Physical Mini 3.** A prepared Bergamot EVT1 ran Linux 4.9.113 AArch64 and Goodwin 0.8.0 (executable SHA-256 prefix `0f4d0adca717`). The panel answered, the microphone socket was listening, and ALSA configured the speaker output. In a separate check, eight manual requests reached recording. All four realtime providers lacked credentials. After each failed request, the logo framebuffer and the brightness of all 28 checked clock segments matched their values before activation. Wake-word activation, audible replies, mute and visible indicator behavior after a successful reply remain unverified in these checks.

## Audio routes and indicators

All twelve inspected images configure the `yio_audio` microphone service on port 9850. The input column gives the configured microphone channel count and the firmware capture route. The output column names the ALSA playback route in the image. KUYASE supplies its own virtual audio devices at boot. Lite, both Lite 2 variants, Mini 1, both Mini 2 variants, Mini 3 and Mini 3 Pro have a Goodwin end-to-end audio result in KUYASE.

| Board | Microphone input | Speaker output | Indicator surfaces in KUYASE |
| --- | --- | --- | --- |
| `yandexmini2` | 4 channels, `hw:0,1` through `default` | `default` → `dmix_spk_plug` | 6 ring LEDs (sysfs), segment clock |
| `yandexmini2nc` | 4 channels, `mics` | `speakers` | 6 ring LEDs (sysfs) |
| `yandexmicro` | 4 channels, `multi_capture` | `default` → `soft_volume` | 3 ring LEDs (sysfs) |
| `plum` | 2 channels, `multi_capture` | `speakers` | 3 ring LEDs (sysfs), segment clock |
| `plumnc` | 2 channels, `multi_capture` | `speakers` | 3 ring LEDs (sysfs) |
| `pickle` | 3 channels, `loopback` | `speakers` | 16 ring LEDs (framebuffer), 6 logo LEDs (separate framebuffer), segment clock |
| `bergamot` | 3 channels, `multi_capture` | `speakers` | 6 logo LEDs (`/dev/fb0`), segment clock |
| `yandexmini` | 4 channels, `audiod` selects `dmicarray` | LinkPlay `default` → `softvol` → `dmixer` → `hw:0,0` on the tested unit | 6 ring LEDs (SN3236 over I²C) |
| `station2` | 4 channels, `mics` | `speakers` | 88-LED panel (framebuffer) |
| `cucumber` | 4 channels, `loopback` | `speakers` | 24 ring LEDs (framebuffer), 6 logo LEDs, segment clock |
| `orion` | 6 channels, `mroute` | `speakers` | 36 ring LEDs (framebuffer), 12 ambient LEDs, 21 × 12 matrix |
| `mango` | 3 channels, `dsp` | `speakers` | 4 ring LEDs (framebuffer), 3 logo LEDs |
| `saturn` | Unknown | Unknown | 1 LED (sysfs, catalog only) |

Audio settings come from the image's `quasar.cfg` and `/etc/asound.conf`. Indicator counts and drivers follow the pinned [KUYASE 1.5.0 board catalog](https://github.com/vypivshiy/kuyase/blob/1.5.0/protocol/src/boards.rs). Goodwin drives three sysfs ring pixels on Lite and Lite 2, six on Mini 2 and the logo framebuffer on Mini 3. Mini 3 Pro uses `/dev/fb0` for the ring and `/dev/fb1` for the logo. Clock-equipped models use the segment brightness controls. [Goodwin indicator driver](../src/model/station/indicators/hardware.rs)
