# Velo: real two-cell seam at Cầu Phú An (TP.HCM)

**Engineering replay only; no Android update or nationwide route claim.** A preselected urban strip tests one actual crossing of Rạch Văn Thánh. Nothing here verifies live signage, safe access, power use, elevation, rendering quality, travel times or device behavior.

## Provenance and recompile

* © OpenStreetMap contributors. [OpenStreetMap attribution and license](https://www.openstreetmap.org/copyright). Input via [BBBike's Saigon extract](https://download.bbbike.org/osm/bbbike/Saigon/). Any database generated from these OSM extracts is subject to [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). The source transformations are included. Keep the attribution and license with the database; this is distinct from the code's licensing.
* PBF: https://download.bbbike.org/osm/bbbike/Saigon/Saigon.osm.pbf (mutable URL); [publisher checksum](https://download.bbbike.org/osm/bbbike/Saigon/CHECKSUM.txt). Header timestamp **2026-12-12T00:00:00Z**, HTTP Last-Modified 2026-12-12T16:19:01Z, exact size **15,912,924 bytes**. Publisher MD5 matched `a53d09ad9fb8f3885206da7c4f9a373e`; local SHA-256 `6f2fc93145966739bdbdcb8d6ddc277aff1b27e29a6cfc4fac45cb40024c4819`. A different daily file is not interchangeable.
* For replay use the identical PBF, Python 3, osmium-tool 1.18.0 and libosmium 2.22.0. Set `PBF` to the verified input and `WORK` to an empty scratch directory outside the checkout. No city PBF, XML, graph packs or run logs are included here. The standard Rust tests do not require this file.

```sh
python3 scripts/regional-proof/prepare.py "$PBF" "$WORK/source"
python3 scripts/regional-proof/compile_cells.py "$WORK/source" "$WORK/cells"
cargo run --locked -p velo-core --example real_seams -- "$WORK/cells"
```

Inspect `data-audit.json` in the source directory and `audit.json` in the cells directory. Coordinates are integral decimal degrees scaled by 10,000,000 (E7). This is the edge-only v1 experiment. The [via-node v2 experiment](VIA_NODE_TURNS.md) is separate.

## Data checks, not legal guarantees

The full city extract contains 1,226,672 nodes, 244,686 ways and 5,297 relations. No node references are missing from ways. The city relation check reports 1,162 missing node, 15,492 missing way and 502 missing relation references. The intermediate rectangular window also has incomplete parent relations. **Neither is assumed relation-complete.** The transport selection explicitly completes restriction relations, then requires zero missing references with both `osmium check-refs -r` and an independent XML membership check. Its 33,525 nodes, 7,782 ways and 301 relations pass. Completeness means present references resolve, not that every real sign or restriction exists in OSM.

The importer does not implement a turn-state automaton. It omits ways belonging to or touching known restriction via nodes, including both via-node and via-way examples. The transport window contains 241 via-node/other and 60 via-way restrictions. Within the cell box 39 ways triggering this exclusion have a vertex inside. Ordinary road walking/biking defaults are **provisional**. Private, permit, unknown, barrier, unsupported directional and conditional cases fail conservatively, including way 35113525 (generic private tag despite specific mode tags), 1125163242 (permit) and 1366273358 (unknown bicycle permission). This loses valid routes as well as blocking uncertain ones. It is not a production access profile.

## What passed

* West/east pair: longitude 106.6990000–106.7180000, latitude 10.7896216–10.7940000; shared longitude **106.7134711**. The seam was selected to pass through original bridge node **5757778743** on [Cầu Phú An, way 469364050](https://www.openstreetmap.org/way/469364050). This particular cut has one portal; no eligible original segment crosses the cut without a node. The compiler rejects a different cut that would require an invented connector. This is intentionally not yet general arbitrary-cell partitioning.
* Reference: 434 source ways, 1,467 unique E7 nodes, 3,088 directed walk edges, 2,356 directed bike edges. Each routed link is checked against consecutive original way references; geometry remains unsimplified inside the selected strip. Edge IDs preserve source way, segment ordinal and direction for this snapshot only. West JSON: 255,175 B (1,121 nodes, 2,364 edges); east JSON: 77,851 B (347 nodes, 724 edges); catalog: 521 B. One shared node is counted in both packs. Not an estimate of national storage or RAM.
* 16 selected anchors × 15 other anchors × 2 profiles = **480 ordered queries**, each checked in both catalog orders against unsplit Dijkstra. Cost tolerance: 0.001 weighted units. Walking: 98 reachable and 142 not reachable. Cycling: 70 reachable and 170 not reachable. This includes 36 successful cross-cell walk routes and 27 cycling routes. Missing paths count only as agreement with the same constrained reference, never as a successful route. The sample intentionally includes blocked and disconnected anchors. It is not a coverage percentage.
* The example from OSM 366388178 to 5777090984 and back measures ~1,398 m; crossing just the selected bridge span is ~62.7 m. Walking goes both ways on a one-way test segment of Đường Ngô Tất Tố; cycling accepts 1894611487 → 1769496222 but not the reverse in these cells. No out-of-window detour is implied. The missing neighbor and wrong expected snapshot are rejected.
* In the mapped water polygon **51253502**, only marked bridge ways 469364050 and 609967146 overlap selected geometry under the fixture's segment/ring test. The separate counterfactual closure check removes both without adding links. The crossing then fails in both directions for both modes. This is not a real closure report. No included node provides a tagged elevation. Bridge layer 1 is a topological layer, not a height in metres.

## Before scaling

Use complete parent references, legal and conditional access profiles, stateful via-node/way turns, OSM exceptions and verified entrances. Generate stable geometric splits and directed portal state for arbitrary cells and compare longer routes against independently checked ground truth. Signed pack catalogs, atomic staging, bounded memory, Android integration, independent map/search/graph coverage and field checks still remain.
