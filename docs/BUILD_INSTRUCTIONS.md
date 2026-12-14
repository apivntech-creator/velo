# Velo Android + Rust Build Instructions

## Prerequisites
- **JDK**: Microsoft OpenJDK 17 (`17.0.19`)
- **Android SDK**: `compileSdk 35`, `targetSdk 35`, `minSdk 26`, Build-Tools `35.0.0`, NDK `28.2.13676358`
- **Rust**: `rustc 1.100.0`, targets `aarch64-linux-android` (release) and `x86_64-linux-android` (local emulator verification only)
- **cargo-ndk**: `4.1.2` (`cargo install cargo-ndk --version 4.1.2 --locked`)
- **Gradle**: `8.13` (via `./gradlew.bat`), **AGP**: `8.9.0`, **Kotlin**: `2.1.10`

## Environment Variables (Windows PowerShell)
```powershell
$env:JAVA_HOME = "C:\Program Files\Microsoft\jdk-17.0.19.10-hotspot"
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
$env:ANDROID_NDK_HOME = "$env:ANDROID_HOME\ndk\28.2.13676358"
$env:PATH = "$env:JAVA_HOME\bin;$env:ANDROID_HOME\platform-tools;$env:PATH"
```

## Build & Verify
1. Prepare verified geodata, Vietnamese glyph PBFs, and Hanoi pilot routing graph:
   ```powershell
   python scripts/prepare_assets.py
   ```
2. Run Rust workspace unit & QA contract tests (`qa/gps.json`, `qa/route-graph.json`, `qa/vn-contract.json`):
   ```powershell
   cargo test --workspace --locked
   ```
3. Run Android unit tests and lint:
   ```powershell
   .\gradlew.bat testDebugUnitTest lintDebug
   ```
4. Build signed ARM64 release APK (packages `arm64-v8a` only, R8 minification & resource shrinking enabled):
   ```powershell
   .\gradlew.bat clean assembleRelease
   ```
   Output APK: `app\build\outputs\apk\release\app-release.apk` (copied to `Velo.apk`).
   Unstripped Rust JNI symbols are archived privately under `build-symbols/arm64-v8a/`.
