# Goodwin Companion

The Tauri 2 mobile app bundles the shared SolidJS panel, the profile launcher and the built-in plugin interfaces. Manage speaker and Manage server open the bundled panel. The on-device loopback host forwards API requests and live events to the selected device and keeps its session scoped to that address. The panel's Profiles link returns to the saved connections on the phone. Open in browser opens the selected device's web panel.

Third-party plugin interfaces run inside Companion in sandboxed frames. The frame receives its package assets and the same scoped plugin API, along with navigation and draft callbacks. For an HTTPS endpoint using a private CA or a self-signed certificate, add its trusted PEM certificate in the Companion profile.

The phone stores profile metadata locally. Each device owns its panel session. The first launch after upgrading from Flutter imports the saved profiles and active selection. Mobile discovery resolves a saved speaker by ID when its IP or port changes.

On ARM64 Android, release builds check GitHub for a newer stable Companion APK on launch and periodically when returning to the app. Choosing **Update** downloads the APK, verifies its checksum and opens the Android installer for confirmation. Android may ask you to allow installs from Goodwin Companion the first time.

## Build from the repository root

```sh
npm ci --prefix web
npm ci --prefix companion
npm run build:ui --prefix companion
npm run test:ui --prefix companion
npm run android:build --prefix companion
```

The Android build uses JDK 17, Android SDK 36, an Android NDK and the Rust target `aarch64-linux-android`. Set `JAVA_HOME`, `ANDROID_HOME` and `NDK_HOME`. Find the ARM64 debug APK under `companion/src-tauri/gen/android/app/build/outputs/apk/universal/debug/`. In-place updates require the same signing key.

The phone-width UI test uses Edge by default. Set `CHROME_PATH` to use another Chromium executable. On macOS with Xcode, run `npm run tauri -- ios init` followed by `npm run tauri -- ios dev` from `companion/`.
