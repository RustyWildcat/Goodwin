# Yandex Station compatibility

Choose the package for a prepared Station reporting `aarch64`. The installer checks the firmware board ID, kernel architecture and the profile embedded in the binary.

| Station | Package |
| --- | --- |
| Lite, 1st generation (`yandexmicro`) | `goodwin-lite-aarch64.tar.gz` (experimental) |
| Mini 2 with clock (`yandexmini2`) | `goodwin-mini2-aarch64.tar.gz` (experimental) |
| Mini 2 without clock (`yandexmini2nc`) | `goodwin-mini2nc-aarch64.tar.gz` (experimental) |
| Mini 3 (`bergamot`) | `goodwin-mini3-aarch64.tar.gz` |

For Lite or Mini 2, pass the matching archive or a directory of Station archives to the current installer with `--package`. Use this installer to migrate a clockless Mini 2 from the earlier combined experimental build. Installation requires the prepared Station service hook `/etc/init.d/S95data-services`. Other boards, including Mini 3 Pro, have no matching package. [Build instructions](development.md#build-for-mini-3) · [Headless installation](mini-3.md#headless-installation) · [Package catalog](../shared/station-profiles.json)

## Goodwin compatibility by model

Checked on 2 December 2026 with local Goodwin 0.8.0 builds. The Mini 3 executable had SHA-256 prefix `c6c5268d29a1` in KUYASE and `0f4d0adca717` on the physical Mini 3. The kernel column gives the vendor kernel release and the ELF architecture of a kernel module in that image. BusyBox gives the architecture of a user-space executable. KUYASE itself booted Linux 6.6.60 AArch64 for every guest.

| Model | KUYASE board | Vendor kernel | BusyBox | Goodwin in KUYASE | Goodwin on hardware |
| --- | --- | --- | --- | --- | --- |
| Mini 2 with clock | `yandexmini2` | 4.9.68 AArch64 | ARM32 | Install, update, restart, voice, ring and clock | Untested |
| Mini 2 without clock | `yandexmini2nc` | 4.9.68 AArch64 | ARM32 | Install, update, restart, voice and ring | Untested |
| Lite (1st gen) | `yandexmicro` | 4.9.68 AArch64 | ARM32 | Install, update, restart, voice and ring | Untested |
| Lite 2 with clock | `plum` | 4.9.113 AArch64 | ARM32 | Panel | Untested |
| Lite 2 without clock | `plumnc` | 4.9.113 AArch64 | ARM32 | Panel | Untested |
| Mini 3 Pro | `pickle` | 5.4.283 AArch64 | AArch64 | Panel | Untested |
| **Mini 3** | **`bergamot`** | 4.9.113 AArch64 | ARM32 | **Install, update, restart, voice** | **Service and panel** |
| Mini (1st gen) | `yandexmini` | 4.9.68 AArch64 | ARM32 | Panel | Untested |
| Station 2 | `station2` | 4.9.68 AArch64 | ARM32 | Panel | Untested |
| Midi | `cucumber` | 5.4.180 AArch64 | ARM32 | Panel | Untested |
| Station 3 | `orion` | 5.4.180 AArch64 | AArch64 | Panel | Untested |
| Street | `mango` | 5.15.137 ARM32 | ARM32 | Panel | Untested. This kernel cannot run the AArch64 binary. |
| Yandex Smart Hub | `saturn` | Unknown | Unknown | No test image | Untested |

Two pairs of images share the same firmware `common.deviceType`. Both Mini 2 models report `yandexmini_2`. The installer and panel updater check for the Mini 2 ring and use the presence of clock LEDs to select the matching profile. Both Lite 2 variants report `plum`. Station 2 reports `yandexmidi`. The table uses KUYASE's distinct board identifiers so the clock and clockless variants can be tracked separately.

- **Lite in KUYASE.** The installer selected the Lite package from a directory of Station archives for both installation and update (Goodwin 0.8.0, executable SHA-256 prefix `e318cb64b95b`). After a service restart the panel still reported `lite` and a ring. A manual voice request reached the local STT, LLM and TTS provider and played 750 Hz followed by 1250 Hz on the guest loopback. All three pixels lit during listening, dimmed during playback and returned to their original brightness and firmware triggers. Muting from the panel closed microphone capture and unmuting reconnected it. Wake-word activation, physical controls, audible playback and visible lights remain untested on hardware.
- **Mini 2 in KUYASE.** Both prepared guest images ran Goodwin 0.8.0 (executable SHA-256 prefixes `74e313734f63` with clock and `02826202b322` without clock). Each guest rejected the other model’s archive, then the headless installer selected its matching package from a shared directory for installation and update. Settings and the hardware profile survived a service restart. A manual request delivered microphone audio to the local STT, LLM and TTS fixture and produced 750 Hz and 1250 Hz on the guest playback loopback. All six ring pixels lit during listening and returned to their prior brightness and firmware triggers after the reply. The clock model also restored all 32 segments of a 12:34 test frame. The clockless model reported only the ring. On both guests, muting the microphone from the panel closed capture, and unmuting reconnected it. Wake-word activation and physical controls, sound and lights still need hardware checks.
- **Mini 3 in KUYASE.** The headless installer installed and updated the package. Settings survived the service restart. A manual request delivered an 840 ms microphone burst to the local provider, traversed STT, LLM and TTS, and produced the expected 750 Hz and 1250 Hz tones in order on the guest playback loopback. [Reproduce the voice test](development.md#run-a-mini-3-scenario-in-kuyase)
- **Panel.** In a disposable guest, the Mini 3 binary printed `0.8.0`. After starting it with a temporary data directory, `GET /api/access` returned the first-run setup state. The headless installer stopped at preflight on these images because they lack the executable `/etc/init.d/S95data-services`. Voice, mute and indicator operation remain untested on these boards.
- **Physical Mini 3.** A prepared Bergamot EVT1 ran Linux 4.9.113 AArch64. Goodwin 0.8.0 was running and the panel answered `/api/access`. The microphone socket was listening on loopback, ALSA configured the speaker output, and the six-pixel logo framebuffer and 32 clock LED entries were present. Wake activation, a heard reply, mute and clock restoration were outside this physical check.

## Audio routes and indicators

All twelve inspected images configure the `yio_audio` microphone service on port 9850. The input column gives the configured microphone channel count and the firmware capture route. The output column names the ALSA playback route in the image. KUYASE supplies its own virtual audio devices at boot. Lite, both Mini 2 variants and Mini 3 have a Goodwin end-to-end audio result in KUYASE.

| Board | Microphone input | Speaker output | Indicator surfaces in KUYASE |
| --- | --- | --- | --- |
| `yandexmini2` | 4 channels, `hw:0,1` through `default` | `default` → `dmix_spk_plug` | 6 ring LEDs (sysfs), segment clock |
| `yandexmini2nc` | 4 channels, `mics` | `speakers` | 6 ring LEDs (sysfs) |
| `yandexmicro` | 4 channels, `multi_capture` | `default` → `soft_volume` | 3 ring LEDs (sysfs) |
| `plum` | 2 channels, `multi_capture` | `speakers` | 3 ring LEDs (sysfs), segment clock |
| `plumnc` | 2 channels, `multi_capture` | `speakers` | 3 ring LEDs (sysfs) |
| `pickle` | 3 channels, `loopback` | `speakers` | 16 ring LEDs (framebuffer), 6 logo LEDs, segment clock |
| `bergamot` | 3 channels, `multi_capture` | `speakers` | 6 logo LEDs (`/dev/fb0`), segment clock |
| `yandexmini` | 4 channels, `audiod` selects `dmicarray` | `softvol` → `hw:0,2` available, active route unverified | 6 ring LEDs (SN3236 over I²C) |
| `station2` | 4 channels, `mics` | `speakers` | 88-LED panel (framebuffer) |
| `cucumber` | 4 channels, `loopback` | `speakers` | 24 ring LEDs (framebuffer), 6 logo LEDs, segment clock |
| `orion` | 6 channels, `mroute` | `speakers` | 36 ring LEDs (framebuffer), 12 ambient LEDs, 21 × 12 matrix |
| `mango` | 3 channels, `dsp` | `speakers` | 4 ring LEDs (framebuffer), 3 logo LEDs |
| `saturn` | Unknown | Unknown | 1 LED (sysfs, catalog only) |

Audio settings come from the image's `quasar.cfg` and `/etc/asound.conf`. Indicator counts and drivers follow the pinned [KUYASE 1.5.0 board catalog](https://github.com/vypivshiy/kuyase/blob/1.5.0/protocol/src/boards.rs). Goodwin drives three sysfs ring pixels on Lite, six on Mini 2 and the logo framebuffer on Mini 3. Clock-equipped models use the segment brightness controls. [Goodwin indicator driver](../src/model/station/indicators/hardware.rs)
