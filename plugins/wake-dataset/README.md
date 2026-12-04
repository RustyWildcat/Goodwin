# Wake-word dataset

Upload `wake-dataset-wasm32.tar.gz` on a Station build with WASM support. Updating the native package to WASM retains the recordings and settings. Open **Wake-word dataset** in the panel. Start collection, then listen to the captured recordings and label each as **Wake word heard** or **No wake word**. You can change or clear a label or delete a recording.

Collection is off on first install. The plugin remembers when you start or stop collection. If collection is on when the speaker restarts, recording resumes without opening the panel. Muting the microphone pauses recording until you unmute it.

The plugin saves a clip when a new frame reaches the configurable minimum score, which defaults to 0.1 and applies to collection only. Overlapping audio is kept as context. A qualifying score in the overlap alone does not save a second clip. Set the minimum to 0 to collect every window. The detector scores audio while listening for the wake word. A normal window lasts 2.56 seconds with a 1.28-second overlap. A wake detection or interruption can end a window early.

Set the storage limit from 1 to 128 MiB in the plugin settings. The default is 4 MiB. On ESP32-S3, the host caps the plugin at 2 MiB and the quota includes its settings file. Other plugins and wake models share the flash partition, so the available space can be smaller. The plugin also allows up to 1,024 recordings. Lowering the limit keeps existing clips and prevents new saves until enough space is available or the limit is raised. **Delete all** stops collection, discards the current window, and removes all saved recordings and labels after confirmation. Plugin removal also deletes its recordings.

**Download labelled dataset** saves a TAR archive with `positive/` and `negative/` folders and a `manifest.json` containing each file's label, capture time, model ID and SHA-256, wake phrase, gain, threshold, and ordered frame scores. Each WAV is mono, 16 kHz, signed 16-bit PCM. New recordings contain the same gain-adjusted samples as the wake detector and have `info.gainApplied` set to `true`. Earlier recordings contain raw PCM and export with `info.gainApplied` set to `false`. The scores correspond to consecutive 80 ms frames evaluated with the recorded gain and the detector's streaming context. Only manually labelled files are exported. The archive leaves the recordings on the Station.

## External storage

Open **Upload settings** in the dataset page. Enter the URL of an existing writable WebDAV directory or another directory that accepts HTTP PUT. ESP32-S3 requires HTTPS. You can set a bearer token in the plugin settings. Update the Goodwin host along with the plugin to enable PUT and scheduled uploads.

**Upload recordings** sends the current backlog, including unlabelled recordings. **Automatically upload recordings** also sends new captures while the panel is closed and resumes the queue after a restart. Both modes leave the clips on the speaker by default. **Delete local clips after confirmed upload** frees their space one at a time. If collection previously stopped at its quota, select **Start collection** after space becomes available.

Each remote file is a JSON object with `formatVersion`, the full `clip` metadata and label, and the base64-encoded PCM WAV in `wav`. The plugin derives the filename from the clip ID, immutable capture metadata and WAV. A retry or a label change updates the same object. Goodwin accepts a completed PUT (HTTP 200, 201 or 204) as confirmation for both audio and metadata. [HTTP PUT semantics](https://www.rfc-editor.org/rfc/rfc9110.html#section-9.3.4)

The dataset page shows the queue length and the last result. Failed transfers retry after 30 seconds. After a restart, select **Upload recordings** again to resume a manual batch.

Group recordings by wake phrase for training and keep overlapping recordings together when splitting training and validation data. Training workflows that require phrase alignment need timestamps for positive examples.
