# Offline road atlas preview

This offline road layer uses a Vietnam extract. It supports **local** walking and cycling requests, not unrestricted cross-country navigation. The small default APK still has the Hanoi pilot; the optional all-in-one APK also contains a verified road atlas. The atlas does not add nationwide addresses, terrain, 3D buildings, photos, live traffic or surveyed legal access. It does not use fetched basemap tiles.

## Try it on Android

1. Install the ARM64 **debug** build (Android 8+, `vn.velo.trail.preview.regions`). It has separate app storage, not an RC8 update. The preview and data are not a Play release.
2. **All-in-one APK:** wait for the first-launch progress indicator. Velo streams the bundled asset to private storage and verifies its exact length and SHA-256 before switching to it. No file picker or network is needed. Allow about 290 MB of free space after installation. A subsequent launch rechecks the file without writing another copy. If storage is insufficient, free space and retry from **Lớp bản đồ → Gói dữ liệu ngoại tuyến**.
3. **Small APK only:** save the matching `Velo-VietNam.velo` on the device. Under **Lớp bản đồ → Gói dữ liệu ngoại tuyến & Kiểm tra SHA-256 → Nhập tệp**, pick the file. Allow about 287 MB free beyond the download for the private copy and reserve. Reimport stages a second copy until validation finishes. The original download can be removed after a successful import.
   Alternatively, in that picker, select exactly three files named `Velo-VietNam.velo.p01`, `.p02`, `.p03` together. They must be the consecutive raw byte ranges of the pinned file (90,000,000 + 90,000,000 + 82,719,909 bytes). The suffix determines order; duplicate, missing, truncated or corrupted input cannot replace the previous atlas.
4. Move to a supported city or zoom to street level (z13+, preferably z16). Long-press a mapped road to set your start, then another to set the destination. Switch **Đi bộ / Xe đạp** to recalculate. A preview is not a GPS fix; guidance requires fresh location. The built-in place search is still limited. The pre-existing opt-in online search is not used by atlas routing.
5. In the small build the same dialog can remove the imported data without deleting trip history. If a route is refused, do not assume the road is closed. Check local signs, crossings, restrictions and conditions independently.

## Source and reproduction

Derived database: © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/), via [Geofabrik Vietnam](https://download.geofabrik.de/asia/vietnam.html). This data notice does not change the software license. Neither the PBF nor an atlas is checked into source control. Bundled editions include the database and its catalog under the same ODbL data notice. Preserve the attribution when redistributing. The optional Saigon input in the compiler is for local experiments only, not accepted by this preview.

- [Dated PBF](https://download.geofabrik.de/asia/vietnam/vietnam-261213.osm.pbf) and [publisher MD5](https://download.geofabrik.de/asia/vietnam/vietnam-261213.osm.pbf.md5); snapshot header `2026-12-13T21:20:59Z`; 335,640,986 bytes. MD5 `81a4a997e6a68ec2426c7ddccca68bd7`, SHA-256 `fc36f230256fd4976afb099940aef5ae3c1879baf64dc5993f89847ecfa64c07`. Dated archives may expire; a newer extract is **not** interchangeable.
- Compiled archive: 262,719,909 bytes, SHA-256 `ba45eb58ef90ce8832a95aaa591ef38d645f001b3700dfeacadbae58e3afa484`. The app checks the exact digest before atomic replacement. Compression differences may change this digest; revalidate a changed archive before updating any pins.
- Build environment: Python 3.12, osmium 4.4.0, zlib 1.3.2, JDK 17, Gradle 8.13, Android SDK 36, NDK 28.2.13676358, Rust with `aarch64-linux-android` target and cargo-ndk. The converter is a desktop tool. Give it extra RAM for the PBF location index and at least 1 GB scratch beyond the PBF. Start with a new output path.

```sh
python3 -m pip install osmium==4.4.0
python3 scripts/regional-proof/test_road_policy.py
python3 scripts/regional-proof/build_roads.py vietnam vietnam-261213.osm.pbf Velo-VietNam.velo
cargo test --locked --workspace
cargo build --locked --release -p velo-android
python3 scripts/regional-proof/probe_roads.py Velo-VietNam.velo target/release/libvelo_android.so probe.json
# Linux host JNI test (Robolectric API 35) and debug APK
export VELO_HOST_JNI="$PWD/target/release"
export VELO_TEST_ARCHIVE="$PWD/Velo-VietNam.velo"
sh gradlew :app:testDebugUnitTest :app:assembleDebug
# Optional all-in-one debug build. Hash and length are checked during the build.
sh gradlew -PveloAtlas="$PWD/Velo-VietNam.velo" :app:testDebugUnitTest :app:assembleDebug
```

The checked ARM64 preview used direct Cargo with the NDK API 26 linker, stripping the JNI library into `app/build/generated/jniLibs/arm64-v8a`, then Gradle with `-x buildRustJni`. That exclusion is only for an already verified cross-build. The standard Gradle task uses cargo-ndk. Optional test resources are enabled only when `VELO_TEST_ARCHIVE` is set.

## Data and limits

- VR01 ZIP, 38,373 nonempty 0.025° cells. Each segment is owned by its first endpoint cell; both endpoints include OSM IDs and exact E7 coordinates. Never connect different IDs just because coordinates are close. 27,384,784 source segments (302,970 across cell boundaries), 54,757,606 directed walking links and 51,220,673 directed cycling links. These are counts of stored links, not verified streets or distance. No missing point references on eligible ways. The largest cell inflates to 385,763 bytes.
- The app reads a local window only (up to 64 cells, 12 per axis, 6 MiB inflated, 240,000 stored points). It rejects empty and oversized requests. Only an unreachable response triggers one retry with a larger halo (0.050° instead of 0.016°), still under a stricter 3 MiB retry limit with unchanged endpoints, mode and snap tolerance. Snaps over 22 m are rejected. A nearer road across a wall or water can still be wrong. A detour outside the window may fail or be suboptimal. No intercity routing or network fallback.
- Eligibility is an approximation of OSM tags, not a legal determination. Unrecognized or conditional access and unsupported direction rules are conservatively excluded. The compiler examined 4,030 restriction relations (735 via-way, 1,411 conditional; counts may overlap). It blocks affected ways/nodes by profile rather than executing time conditions or full turns. Generic turning restrictions do not block pedestrians; explicit bicycle exemptions are respected for simple generic restrictions. The separate via-node research engine is **not** the Android atlas router. Missing tags, local law, gates, ferry crossings, side-of-road and grade separation can all cause wrong results.
- The offline overlay shows road centerlines for the current profile, not a complete basemap. Zoom-level simplification and display limits do not change the graph used by the router.

## Islands and unsupported travel

Offline search and display use the pre-existing [point layer](../app/src/main/assets/data/vn_islands.geojson) and [project provenance notes](GEODATA_PROVENANCE.md), not road coverage inferred from the country filename. There are two group anchors and 6 + 8 island points. In the corresponding extents the atlas has no road cells for Hoàng Sa and only sparse, unnamed geometry around Trường Sa. Neither the named markers nor a few mapped segments establish public access. Both groups are display-only; no walk or bike guidance from or to a point in either box. These point labels do not represent surveyed coastlines or an official boundary service.

## Validation of this edition

30 Rust tests and two Python policy tests passed. On the pinned edition the host probe selects the nearest named road node permitting both profiles in both directions around 12 fixed location pairs. Each pair was tested both ways and in each mode. Endpoints were not changed after failures. Host JNI generated road features at 12/12 origins. This is a small biased sample, **not** an estimated success rate for Vietnam.

| Fixed ordered queries | Ordinary route geometry | Long detour, preview only | No route |
|---|---:|---:|---:|
| Walk | 22 | 0 | 2 |
| Cycle | 20 | 2 | 2 |

- The original crop returned 42/48 geometries. The bounded retry returned two additional ones across Đà Nẵng (8 → 24 cells, 1,610,602 bytes). These 18.09/17.73 km cycle detours for a much shorter displacement likely reflect excluded crossings. Any route over both 1 km and four times the direct distance is **preview only**; guidance is disabled, including during rerouting. In all, 28 geometries crossed grid cells including those two previews.
- The central TP.HCM pair remains unreachable in both modes and directions. The destination, OSM node 6938221609, belongs to a 29-node alley component. The three mapped connectors in this snapshot touch gates 11237403109, 14302477472 or 12518027091; the last is tagged `access=permissive`. This edition deliberately treats them all as blocked rather than assuming current passage. It does not establish that access is legally forbidden. The separate Cầu Phú An example in the city succeeded.
- API 35 Robolectric tests with native host JNI exercised the bundled cold start and separate picker flow, three-part streaming in shuffled order, malformed replacements and recovery, Canvas road data, style JSON, Mai Châu mode switching, the two long detours, four gate refusals, lack of fresh GPS, empty and oversized requests. Both island groups were searched with and without Vietnamese accents and their fallback camera targets verified. This was **not** an installed phone, GPU rendering test, GPS field trial or measurement of handset performance. Live permissions, service restarts, background tracking, camera behavior and screen visibility on physical hardware remain field gates.
