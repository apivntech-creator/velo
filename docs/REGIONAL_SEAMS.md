# Two-shard offline routing proof

This is native Rust library code, not an APK, a national graph or a data download. No new files from a map provider are needed. `tests/shard_seams.rs` defines a small invented network; its positions are not real-world directions.

## Reproduce from the repository root

```sh
cargo test --locked -p velo-core --test shard_seams
```

## What is checked

* The caller supplies one **trusted** catalog, the expected dataset version, and a local reader keyed by numeric shard ID. Version 1 permits only directed-edge semantics. Both shards must be present, even for a local trip whose shortest path might leave and re-enter the first shard. Read lengths and SHA-256 must match. A digest alone does not authenticate a catalog.
* Two adjacent integral E7 rectangles may touch but not overlap. Both owners must agree on every declared portal ID and coordinate. The edge list is directed and each edge has one owner. Different node IDs remain disconnected even at identical coordinates. No guessed ferry, reverse link or endpoint snap is permitted.
* Mode mask 1 is walking, 4 cycling and 5 both. Each road retains the original graph flags. An absent profile is distinct from a disconnected route. A* returns weighted cost, physical metres and global node and directed edge IDs, including the approach to each seam. Dijkstra on the unsplit synthetic graph checks all 30 ordered, distinct anchor pairs for each mode, in both catalog orders. Walking may take the stairs; cycling detours and has no reverse path.
* Coverage here means adjacent routing bounds and exact known graph anchors only. No map tiles, search results or inferred roads count as routing evidence.

## Limits and next data gate

Only the nominated pair is opened and combined in memory. This is not a country-scale paging scheme. Caps per file: 32 KiB catalog, 512 KiB shard, 4,096 nodes and 8,192 directed links per shard; not resident memory measurements. No signed updater, global corridor selector, JNI/UI connection, turn relations, barrier handling, shore entrances or real-world access audit is provided. Unknown fields and unsupported semantics fail closed.

See [Cầu Phú An](PHU_AN_SEAM.md) for a limited real-data trial and [via-node turns](VIA_NODE_TURNS.md) for a separate v2 experiment. Before scale-up, measure bytes, peak working set, update headroom, latency and battery on target devices. Map, routing and search coverage must be reported independently.
