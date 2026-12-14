# Velo

Velo is an Android walking and cycling prototype with a Rust tracking and routing core. The small build has a Hanoi pilot. A [bundled or imported Vietnam road atlas](docs/REGIONAL_ROADS.md) adds offline road centerlines and short, local walking and cycling requests on Android. It does not provide nationwide address search, intercity routing or verified access everywhere. This source update does not restore the RC8 APK's Android UI or its build state, and is not a signed release.

## Android road preview

For a single offline debug APK, prepare the [pinned OSM input and build the atlas](docs/REGIONAL_ROADS.md), then run:

```sh
sh gradlew -PveloAtlas="$PWD/Velo-VietNam.velo" :app:assembleDebug
```

No download or picker is needed at first launch of that edition. Let it finish verifying the bundled data, then zoom to street level and long-press a mapped road to choose the origin and destination. Switch between walking and cycling to recalculate. Without the build property, the small debug APK accepts a verified local file or three ordered parts.

The fixed 48-query host sample found 42 ordinary routes, two long detours restricted to preview and four gated-alley refusals. See [coverage, reproduction and remaining checks](docs/REGIONAL_ROADS.md). Neither a rendered overview nor a successful host test certifies a road for field use.

## Try the routing tests

From the repository root, with stable Rust and the locked dependencies available:

```sh
cargo test --locked -p velo-core
```

The core tests cover slow walking speed estimates, preserving a live trip's mode, partial one-way edges, maneuver timing and false arrivals on folded routes. They use the bundled Hanoi pilot and local test fixtures, not a routing service.

Three separate experiments explore offline data boundaries:

- [Two-cell routing](docs/REGIONAL_SEAMS.md): match explicit, directed seam nodes and reject missing or mismatched neighbors.
- [Cầu Phú An](docs/PHU_AN_SEAM.md): compare a pair of cells with an unsplit reference built from one pinned Saigon extract. Reproduction requires the exact source file; the city extract is not included.
- [Via-node restrictions](docs/VIA_NODE_TURNS.md): preserve the incoming edge across a boundary and test bicycle exceptions and pedestrian-specific rules. Conditional and via-way restrictions are unsupported.

Those three research experiments are distinct from the Android atlas implementation. They do not verify current signage, road safety, field performance or countrywide coverage.

## Test data

The two [OSM movement fixtures](crates/velo-core/tests/fixtures/via-node/NOTICE.md) are © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), via BBBike, provided under [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). This data notice does not change the software license.
