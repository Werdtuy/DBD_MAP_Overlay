# DBD Companion Overlay

Beta 2.75 is a Windows x64 overlay written in Rust with a native Qt 6 interface. It provides map selection, OCR detection, global hotkeys, profiles, escape streaks and a live preview.

## Install or upgrade

Download [DBDCompanionOverlay.zip](https://github.com/Werdtuy/DBD_MAP_Overlay/releases/download/latest-beta/DBDCompanionOverlay.zip), extract all five files into a dedicated writable folder and open DBDCompanionOverlay.exe. No Python installation is needed. For OCR, install Tesseract 5 with English language data.

From Beta 2.61, close other overlay instances, use the in-app updater, then reopen the app in the same location under the same Windows account. The first launch backs up settings and the Windows-protected license in `config/migration-backup-2.61`. Online validation still applies. Keep the original folder and your Maps directory.

If prompted, choosing Yes permanently deletes detected Python files throughout the dedicated DBDCompanionOverlay folder, including custom plugin scripts. Choose No to keep those files.

## Build on Windows

Use PowerShell 7.2+, Rust stable for x86_64-pc-windows-gnu with llvm-tools, Qt 6.8 MinGW x64 and MinGW 13.1. The Qt bridge in `native/qt.cpp` is built with g++. The launcher embeds the application, Qt libraries and textures.

For release builds, maintainers must supply the private 32-byte configuration key in `native/config.bin` and encrypted service configurations in `local/license_config.json` and `local/streak_config.json`. Never commit these local files. The OCR and map tests require Tesseract 5 with English data and at least one map image in Maps. A copy of tests/sample.png named Maps/Blood Lodge.png works as a fixture.

```powershell
rustup default stable-x86_64-pc-windows-gnu
rustup component add llvm-tools
./build.ps1 -Qt C:/Qt/6.8.0/mingw_64 -Gcc C:/Qt/Tools/mingw1310_64/bin
```

Use -TestOnly to stop after the native bridge build and Rust tests. The full build produces DBDCompanionOverlay.zip and update_manifest.json in target/migration. Also publish every ZIP from target/migration/components as a separate asset on the same release, with filenames unchanged. From 2.64 onward the existing launcher downloads only changed components, checks their hashes, and restarts in the original folder. Keep the launcher and version.json together. Builds 2.62 and 2.63 require a one-time replacement of DBDCompanionOverlay.exe and version.json in the original installation after closing the overlay. The GitHub workflow checks formatting and Rust compilation with a dummy key. It cannot publish releases.

The earlier Python build is available at [Beta 2.61](https://github.com/Werdtuy/DBD_MAP_Overlay/releases/tag/beta-2.61).
