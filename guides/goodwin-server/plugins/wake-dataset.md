# Wake-word dataset

**Baseline.** [Wake-word dataset](../../../plugins/wake-dataset/README.md) captures detector windows on the Station, stores clips and labels locally and exports a labelled archive.

**Changes.** Declare a Station capture role requiring local wake events and storage. Preserve per-instance collection state, detector settings, quota, model metadata, gain semantics and existing clips/labels. The house panel can show collection status and direct an authorized operation to one selected Station. Require explicit authorized access for audio preview, labelling, deletion and archive download. Keep capture local during server outages. No automatic transfer of clips or raw detector streams on enrollment, inventory or settings synchronization. Speaker profile enrollment uses its own consent and data lifecycle.

**Migration.** Keep current IDs, artifacts and Station-specific limits. Show the device name and current collection state when editing or deleting. Stop collection and confirm deletion for the selected instance using the existing behavior.

**Acceptance.** Enable collection on one of two Stations, mute it, reconnect and verify exactly which instance collected and retained clips. Confirm ambiguous targets cannot delete data, and unauthorized clients cannot access a recording. Inspect ordinary home traffic for absence of audio clips. Export and validate labels and metadata from legacy and newly captured samples. Exercise ESP storage limits on supported builds.
