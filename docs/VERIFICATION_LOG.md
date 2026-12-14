# Velo Verification Log

## 1. Binary & Signing Verification (`Velo.apk`)
- **Package**: `vn.velo.trail.preview` (`versionCode = 5`, `versionName = "0.5.0-neon"`), coexists with RC4 (`vn.velo.trail`, v4).
- **SDK**: `minSdkVersion = 26`, `targetSdkVersion = 35`, `compileSdk = 35`, `ndkVersion = 28.2.13676358`.
- **ABI**: `arm64-v8a` only (`lib/arm64-v8a/libmaplibre.so` 11,072,808 bytes; `lib/arm64-v8a/libvelo_android.so` 538,832 bytes stripped with `opt-level = "z"`, thin LTO; `opt-level = "s"` was 564,560 bytes).
- **APK Size**: Compressed `16,045,750` bytes (15.30 MB); uncompressed APK contents `19,669,648` bytes (18.76 MB).
- **Signing (`apksigner verify`)**: V2 + V3 verified. Certificate DN `CN=Velo Preview, OU=Engineering, O=Velo, L=Hanoi, C=VN`; SHA-256 `cc6388eb58115c0a92582f6515e50e9b18e28a696d3cf498b4f4db6bba79807f`.
- **16 KB Page Alignment**:
  - `zipalign -c -P 16 -v 4 Velo.apk`: `Verification succesful` (`lib/arm64-v8a/libmaplibre.so` and `lib/arm64-v8a/libvelo_android.so` both stored uncompressed and 16 KB aligned).
  - `llvm-readelf -l`: all `PT_LOAD` segments in both `libmaplibre.so` and `libvelo_android.so` have `Align = 0x4000`.
- **Packaging Hygiene**: Zero `x86_64`, `armeabi-v7a`, `qa/`, `qa-captures/`, `reference/`, `.jks`, `signing.properties`, or host binaries in `Velo.apk`. Unstripped symbols archived privately under `build-symbols/arm64-v8a/`.

## 2. Automated Test Results
- `cargo test --workspace --locked`:
  - `camera_and_3d_tests`: 2 passed (`test_camera_heading_wrap_freeze_and_modes`, `test_mvt_holes_and_3d_detail_budget_on_seed_tile`).
  - `qa_gps_contract`: 3 passed (all 8 `Neon/qa/gps.json` cases, `seed/core.rs` baseline & NaN/antimeridian guards, 30-min continuity, checkpoint recovery, segmented GPX export, 10,000-point replay).
  - `qa_route_contract`: 2 passed (all 5 `Neon/qa/route-graph.json` cases with A* & Dijkstra, Hanoi pilot `.velograph` 13,262 nodes / 30,702 directed edges A* == Dijkstra verification, out-of-coverage message, return-to-start, sustained deviation reroute & prompt deduplication).
  - `qa_vn_contract`: 1 passed (`Neon/qa/vn-contract.json` positive & 3 negative tests catching missing group, reversed IDs, and missing Vietnamese glyph).
- `./gradlew.bat testDebugUnitTest lintDebug`: Passed cleanly with zero fatal errors.
- `./gradlew.bat connectedDebugAndroidTest -PveloAbi=x86_64` on `Pixel_API_36` (`x86_64` Android 16 emulator): 2/2 passed (0 skipped, 0 failed) — Vietnam validation, SHA-256 pack verification, accented/unaccented search, Hanoi routing + out-of-coverage + open-sea refusal, 10 consecutive Day/Night style reloads, Canvas 2D fallback launch, SQLite 35-trip non-eviction + segmented GPX export.

## 3. Emulator Runtime & Visual Captures (`Pixel_API_36`, `-gpu host`)
- Cold-start `am start -W` times observed: `1389 ms`–`1591 ms` (MapLibre), `2194 ms` (Canvas 2D fallback).
- Memory (`dumpsys meminfo vn.velo.trail.preview`): `TOTAL PSS: 111,395 KB`, `Native Heap: 35,848 KB`, `Dalvik Heap: 15,596 KB`.
- Visual captures inspected in `qa-captures/` (never packaged):
  - `vn_overview_412x915_day.png`, `vn_overview_412x915_night.png`, `vn_overview_360x800_day.png`, `vn_overview_fallback.png`: **Quần đảo Hoàng Sa**, **Quần đảo Trường Sa**, **Hà Nội**, **Đà Nẵng**, **TP. Hồ Chí Minh**, and **VIỆT NAM** all readable without occlusion.
  - `rc4_compare_day.png`, `rc4_compare_night.png`: 3D Hoàn Kiếm view at `[105.8525, 21.03155], z17.45, pitch 58°, bearing 118°` with stepped roofs, shadows, foliage, `#008864` / `#66FFDD` route, and Vietnamese street labels.
  - `hanoi_other_street.png` (Ba Đình), `danang_city.png` (Cầu Rồng): verified zero lake-specific geometry leakage.

## 4. Unverified Scope
- **Physical ARM64 Pixel 7 hardware runtime**: No physical ARM64 device was attached during build/verification; `arm64-v8a` binary compatibility, ELF alignment, and signing are verified statically, while live Android execution and visual renders were verified on the `Pixel_API_36` (`x86_64`) emulator.
