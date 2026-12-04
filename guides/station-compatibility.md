# Yandex Station compatibility

**Mini 3 (`bergamot`) is the only Station with an installable Goodwin package.** Select `goodwin-mini3-aarch64.tar.gz` for a prepared Mini 3 reporting `aarch64`. Mini 3 Pro (`pickle`) and all other boards below have no matching package. The installer checks the firmware board ID, kernel architecture and binary profile. [Mini 3 installation](mini-3.md#desktop-installer) · [Package catalog](../shared/station-profiles.json)

## Firmware and Goodwin runs

Checked on 2 December 2026 with local Goodwin 0.8.0 builds. The Goodwin executable had SHA-256 prefix `9b4234fb1ab1` in KUYASE and `0f4d0adca717` on the physical Mini 3. Each firmware ID below identifies the **image tested in KUYASE**. The kernel column gives the vendor kernel release and the ELF architecture of a kernel module in that image. BusyBox gives the architecture of a user-space executable. KUYASE itself booted Linux 6.6.60 AArch64 for every guest.

| Model | KUYASE board | Firmware in image | Vendor kernel | BusyBox | Goodwin in KUYASE | Goodwin on hardware |
| --- | --- | --- | --- | --- | --- | --- |
| Mini 2 with clock | `yandexmini2` | `0.369.1.25.4712742930.20260928.299` | 4.9.68 AArch64 | ARM32 | Panel | Untested |
| Mini 2 without clock | `yandexmini2nc` | `0.369.1.50.4794659041.20261021.299` | 4.9.68 AArch64 | ARM32 | Panel | Untested |
| Lite (1st gen) | `yandexmicro` | `0.369.1.46.4778262442.20261013.297` | 4.9.68 AArch64 | ARM32 | Panel | Untested |
| Lite 2 with clock | `plum` | `0.369.1.50.4795647582.20261021.133` | 4.9.113 AArch64 | ARM32 | Panel | Untested |
| Lite 2 without clock | `plumnc` | `0.369.1.50.4794654278.20261021.133` | 4.9.113 AArch64 | ARM32 | Panel | Untested |
| Mini 3 Pro | `pickle` | `0.369.1.50.4795647264.20261021.107` | 5.4.283 AArch64 | AArch64 | Panel | Untested |
| **Mini 3** | **`bergamot`** | `0.373.1.13.4818984688.20261030.121` | 4.9.113 AArch64 | ARM32 | **Install, update, restart, voice** | **Service and panel** |
| Mini (1st gen) | `yandexmini` | `1.266.4.40.2633723173.20241021` | 4.9.68 AArch64 | ARM32 | Panel | Untested |
| Station 2 | `station2` | `0.369.1.50.4794649087.20261021.295` | 4.9.68 AArch64 | ARM32 | Panel | Untested |
| Midi | `cucumber` | `0.369.1.50.4794663100.20261021.160` | 5.4.180 AArch64 | ARM32 | Panel | Untested |
| Station 3 | `orion` | `0.13.1.36.3322101745.20250823.factory-13` | 5.4.180 AArch64 | AArch64 | Panel | Untested |
| Street | `mango` | `0.369.1.50.4794659377.20261021.93` | 5.15.137 ARM32 | ARM32 | Panel | Untested. This kernel cannot run the AArch64 binary. |
| Yandex Smart Hub | `saturn` | No test image | Unknown | Unknown | Untested | Untested |

Two pairs of images share the same firmware `common.deviceType`. Both Mini 2 variants report `yandexmini_2`, and both Lite 2 variants report `plum`. Station 2 reports `yandexmidi`. The table uses KUYASE's distinct board identifiers so the clock and clockless variants can be tracked separately.

- **Mini 3 in KUYASE.** The headless installer installed and updated the package. Settings survived the service restart. A manual request delivered an 880 ms microphone burst to the local provider, traversed STT, LLM and TTS, and produced the expected 750 Hz and 1250 Hz tones in order on the guest playback loopback. [Reproduce the voice test](development.md#run-a-mini-3-scenario-in-kuyase)
- **Panel.** In a disposable guest, the Mini 3 binary printed `0.8.0`. After starting it with a temporary data directory, `GET /api/access` returned the first-run setup state. The headless installer stopped at preflight on these images because they lack the executable `/etc/init.d/S95data-services`. Voice, mute and indicator operation remain untested on these boards.
- **Physical Mini 3.** A prepared Bergamot EVT1 reported firmware `0.374.1.27.4855324092.20261113.122` and Linux 4.9.113 AArch64. Goodwin 0.8.0 was running and the panel answered `/api/access`. The microphone socket was listening on loopback, ALSA configured the speaker output, and the six-pixel logo framebuffer and 32 clock LED entries were present. Wake activation, a heard reply, mute and clock restoration were outside this physical check.

## Audio routes and indicators

All twelve inspected images configure the `yio_audio` microphone service on port 9850. The input column gives the configured microphone channel count and the firmware capture route. The output column names the ALSA playback route in the image. KUYASE supplies its own virtual audio devices at boot. Only the Mini 3 row has a Goodwin end-to-end audio result.

| Board | Microphone input | Speaker output | Indicator surfaces in KUYASE |
| --- | --- | --- | --- |
| `yandexmini2` | 4 channels, `hw:0,1` through `default` | `default` → `dmix_spk_plug` | 6 ring LEDs (sysfs), segment clock |
| `yandexmini2nc` | 4 channels, `mics` | `speakers` | 6 ring LEDs (sysfs) |
| `yandexmicro` | 4 channels, `multi_capture` | `soft_volume` | 3 ring LEDs (sysfs) |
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

Firmware identifiers come from `/system/vendor/quasar/version_full`. Audio settings come from the image's `quasar.cfg` and `/etc/asound.conf`. Indicator counts and drivers follow the pinned [KUYASE 1.5.0 board catalog](https://github.com/vypivshiy/kuyase/blob/1.5.0/protocol/src/boards.rs). Goodwin's Mini 3 driver uses the logo framebuffer and the clock segment brightness controls. [Goodwin indicator driver](../src/model/mini3/indicators/hardware.rs)
