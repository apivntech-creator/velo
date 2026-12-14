# Via-node turns across a pair of routing cells

This bounded Rust test case is separate from Android navigation. `Corridor::open_turns` requires a **trusted** v2 catalog (`directed-via-node-v2`), its nonempty turn table, a caller-pinned snapshot and exactly two matching v2 shards. It rejects an edge-only v1 pair rather than dropping rules. The legacy v1 API stays separate. SHA-256 binds payloads to catalog entries but does not authenticate the catalog itself.

The catalog resolves each relation to one directed approach edge, one via node and one directed exit edge. Validation checks unique relation IDs, adjacency, the exact junction, supported tags and conflicts. The loader cannot discover a relation omitted by the publisher, or detect convincing but wrongly assigned edge IDs. The producer must resolve the actual directional OSM members, including any roads belonging to a different cell.

The search state is the last directed edge, including parallel edges. An approach that reaches the same junction at a higher cost may still be the only valid continuation. Use `route` for a fresh start or one end-to-end search. At a known handoff, `route_after(profile, via_node, destination, incoming_edge)` validates the prior edge's direction and access and prices only the remaining leg. The caller must retain the actual same-snapshot edge, not infer one from a coordinate. Never restart a continuing leg as a fresh route to avoid a restriction.

## Supported subset

* One unconditional `restriction`, `restriction:bicycle` or `restriction:foot` under `type=restriction`. Generic movement rules apply to bicycles here, not pedestrians. A semicolon-delimited recognized `except` list on a generic rule may exempt bicycles. A turn exemption cannot grant road access or undo a one-way street.
* `no_` and `only_` with `left_turn`, `right_turn` or `straight_on`. The directed pair defines the movement; no bearing or text matching is used. Conditions, via ways, unknown values/fields, multiple movement keys, ambiguous exemptions, U-turn relations and incompatible obligations reject the catalog. These are not comprehensive local traffic rules. See [OSM restriction relations](https://wiki.openstreetmap.org/wiki/Relation:restriction).
* Limits: 128 rules, 64 outgoing links per node, plus the [pair limits](REGIONAL_SEAMS.md). This is a proof with both cells resident, not a phone memory benchmark.

## Replay

```sh
cargo test --locked -p velo-core --test via_nodes
```

The independent Dijkstra oracle checks 145 synthetic fresh and resumed requests plus 24 fresh queries on two real, isolated movements in both catalog orders. The tests also check resuming each movement at the boundary, alternate approaches, parallel links, direction, integrity, unsupported data and conflicting rules. These are parity comparisons, not a count of successful real trips.

The two data fixtures are [documented here](../crates/velo-core/tests/fixtures/via-node/NOTICE.md). To regenerate them from the **identical** verified Saigon extract, set `PBF` to the file and `WORK` to an empty directory outside the checkout. Use Python 3 and osmium-tool 1.18.0. The extractor verifies the source digest and transport reference closure. Keep raw intermediates out of the repository.

```sh
python3 scripts/regional-proof/prepare.py "$PBF" "$WORK/source"
python3 scripts/regional-proof/compile_turns.py "$WORK/source" "$WORK/turns"
for id in 15625116 15920862; do
  cmp "$WORK/turns/$id.json" "crates/velo-core/tests/fixtures/via-node/$id.json"
done
```

The fixture builder accepts precisely those two relation IDs with pinned members and tags; it does not process all other restrictions. Each case uses the two immediately adjacent source segments, not an entire junction. A blocked movement is not proof that no detour exists in the city. Conversely, missing or stale signs, unmodeled barriers, ambiguous approaches, a lost incoming edge or a permitted loop that returns from a different direction can yield an inappropriate real-world route. No general via-way history, conditional schedules, validated legal defaults, signed pack updater, field test or nationwide coverage is provided.
