# USSync

[![Checks](https://github.com/JoseGarciaMayen/ussync/actions/workflows/checks.yml/badge.svg)](https://github.com/JoseGarciaMayen/ussync/actions/workflows/checks.yml)
[![Release](https://img.shields.io/github/v/release/JoseGarciaMayen/ussync?label=Download%20APK&logo=android)](https://github.com/JoseGarciaMayen/ussync/releases/latest)

USSync is an application designed to autonomously synchronize course materials from the University of Seville (Enseñanza Virtual / Blackboard Learn and SEVIUS).

Your phone can query university portals, detect new materials or professor updates, apply your custom rules, and keep course documents organized in a local folder of your choice (for example, replicated with your PC or tablet via Syncthing).

It also includes a **native desktop app for Linux and Windows** that acts as the primary downloader and configuration hub: library tree explorer, folder layout editor, and reorganization with dry-run preview.

*Leer en español: [README en español](README.md)*

```mermaid
flowchart TD
  EV["Enseñanza Virtual (Blackboard)"] --> PC["USSync PC (primary)"]
  SE["SEVIUS (Faculty Portal)"] --> PC
  PC --> L["Local Library"]
  L -.-> S["Syncthing (Optional)"]
  S -.-> PH["USSync Android (backup)"]
  PH --> EV
  PH --> SE
  PH --> LPH["Phone Library"]
  PC <--> M[".ussync (shared config & catalog)"]
  PH <--> M
```

---

## Key Features

- **Secure Authentication:** Standard University of Seville SSO and MFA login completed inside an official WebView. USSync never asks for, handles, or stores your university credentials or password; the session is preserved using local sandboxed cookies on your device.
- **Adaptive Release Support:** Native support for Blackboard Learn Adaptive Release rules. When files have scheduled release constraints (e.g., zip files with future release dates), the app displays the exact availability date and time instead of failing with HTTP 404 errors.
- **Smart Catalog Reconciliation:** Automatically detects new, updated, and removed documents. Files removed from university portals are never deleted from your local device.
- **Customizable Rules & Filters:**
  - Auto-download, ask, or ignore materials based on course, folder path, file extension, or file size limits.
  - Blacklist specific formats (e.g. video recordings or audio files) to save storage and mobile data.
- **Customizable Layout:** Choose your library folder structure using a template (`{asignatura}`, `{curso}`, `{ruta}`, `{extension}`, `{origen}`) or built-in presets. New downloads follow that structure.
- **No Duplicates on Reorganize:** If you move or rename folders on your PC and Syncthing propagates the changes to your phone, USSync matches files by path, name, size, and hash, updates its internal location, and never re-downloads duplicates to the old path.
- **Annotated Notes Protection:** If you edit or annotate a PDF locally, its file hash changes; if the professor later uploads a revised version, USSync never overwrites your notes silently, keeping both copies intact.
- **Reliable Background Sync:** Powered by Android WorkManager with configurable polling frequency, battery-saver checks, Wi-Fi-only restrictions, and scheduled quiet hours.
- **Built-in Auto-Updater:** Checks GitHub Releases for new updates, downloads the APK with a live progress bar, and triggers native Android package installation directly without requiring manual browser downloads.

---

## Download & Installation

1. Download the latest **[USSync.apk](https://github.com/JoseGarciaMayen/ussync/releases/latest)** from GitHub Releases.
2. Open the file on your Android device and grant permission to install unknown apps from your browser or file manager if prompted.
3. Allow the app to check for and install updates. Future releases will be notified and updated seamlessly from within the app.

---

## Multi-Device Sync with PC or Tablet (Optional)

If you use Syncthing or any other sync software:
1. In USSync, pick your library destination folder on internal storage or SD card via Android's Storage Access Framework (SAF).
2. Configure Syncthing to share only that selected library folder with your computer or tablet.
3. Never share USSync's private internal application folder, database, or cache; all tokens and session state remain strictly private on Android.

---

## Desktop App (PC)

The desktop app targets **Linux and Windows** following a *primary PC, backup phone* model:

- **Primary PC:** sign in, scan, download, and organize folders comfortably.
- **Backup phone:** keep the Android app for manual downloads when the PC is off.
- **Shared state:** both read and write their own shard inside `.ussync/`, a hidden folder in the library, avoiding write conflicts over Syncthing.
- **No duplicates:** moving files on PC is propagated via Syncthing and reconciled by name, size, and hash without re-downloading.

See [`docs/DESKTOP_ARCHITECTURE.md`](docs/DESKTOP_ARCHITECTURE.md) for architecture details.

### Building the Desktop App

Requirements: Rust 1.85+, Node 20+, and Tauri system dependencies on Linux (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`).

```bash
cargo test -p ussync-core -p ussync-net -p ussync-app
cd desktop && npm install && npm run build
npm run tauri build
```

---

## Building from Source

USSync is a modern native Android application built with Kotlin and Jetpack Compose.

### Requirements:
- JDK 17 (`JAVA_HOME`, or a standard installation the script can detect).
- Android SDK 35 with `platform-tools`.
- Android Studio is optional: the command-line tools are enough.

`local.properties` is machine-specific and ignored by git. Android Studio or
`android-install.sh` generates it with your SDK path; don't commit it. To point to
the SDK manually:

```bash
export ANDROID_HOME="$HOME/Android/Sdk"   # or ANDROID_SDK_ROOT
```

`android-install.sh` looks for the SDK in `ANDROID_SDK_ROOT`, `ANDROID_HOME`,
`local.properties`, `~/Android/Sdk`, `~/Library/Android/sdk`, `/usr/lib/android-sdk`
and in `Android/Sdk` inside the repository itself.

### Useful Commands:

- **Run Unit Tests:**
  ```bash
  ./gradlew testDebugUnitTest
  ```
- **Build Debug APK:**
  ```bash
  ./gradlew assembleDebug
  ```
- **Build Release APK:**
  ```bash
  ./gradlew assembleRelease
  ```
  Release signing requires `USSYNC_RELEASE_STORE_FILE`,
  `USSYNC_RELEASE_STORE_PASSWORD`, `USSYNC_RELEASE_KEY_ALIAS`, and
  `USSYNC_RELEASE_KEY_PASSWORD`. The signing key is not stored in the repository.
  The GitHub Actions workflow also requires the secrets
  `USSYNC_RELEASE_KEYSTORE_BASE64`, `USSYNC_RELEASE_STORE_PASSWORD`,
  `USSYNC_RELEASE_KEY_ALIAS`, and `USSYNC_RELEASE_KEY_PASSWORD`.
- **Install on ADB-connected device:**
  ```bash
  ./android-install.sh
  ```

---

## Disclaimer

USSync is an independent open-source project and is not affiliated with, maintained by, or officially endorsed by the Universidad de Sevilla. The repository does not host private academic contents, student data, or personal credentials.
