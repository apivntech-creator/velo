# Velo

Velo is an Android walking and cycling prototype with a Rust tracking and routing core. **The Android app still uses its original Hanoi pilot integration.** A nationwide overview does not imply nationwide search or directions. This source update does not restore the RC8 APK's Android UI or its build state, and is not a signed release.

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

These experiments are not connected to Android navigation. They do not verify current signage, road safety, field performance or countrywide coverage.

## Test data

The two [OSM movement fixtures](crates/velo-core/tests/fixtures/via-node/NOTICE.md) are © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), via BBBike, provided under [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). This data notice does not change the software license.
