# Alarms

Install `alarms-wasm32.tar.gz` from **Plugins**. Open **Alarms** in the speaker panel or Goodwin Companion and set the time. Leave the date and weekdays blank for the next occurrence. Choose a date for a one-off alarm, or select weekdays for a weekly repeat.

The form suggests the browser's IANA time zone for the first alarm. The plugin remembers the first alarm's zone as the default for voice commands. Each alarm keeps its own zone.

Example voice requests with a tool-capable assistant

- “Set an alarm for seven tomorrow.”
- “Wake me at seven on weekdays.”
- “Which alarms are enabled?”
- “Stop the alarm.”
- “Snooze the alarm.”

The selected speaker stores and plays the alarms. Once its clock is synchronized, it can ring without an internet connection. If it restarts, it resumes an active ring and catches up on occurrences from the previous five minutes. It plays the Goodwin signal at intervals for up to one minute. Snoozing plays the signal again in ten minutes and keeps scheduled repeats.

For a nonexistent local time during a daylight-saving transition, the alarm moves forward by the offset change. When the same local time occurs twice, it rings at the first occurrence.

Build the package with `bash scripts/build-wasm-plugins.sh --package-dir target/plugins`.
