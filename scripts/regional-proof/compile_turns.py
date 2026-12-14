#!/usr/bin/env python3
"""Build exactly two tiny, isolated, directed OSM movements, not whole junctions."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

from import_osm import BOTH, SNAPSHOT, classify, make_edges, parse_xml
from prepare import SHA

# (relation, from way, via node, to way, approach, exit, except)
CASES = [
    (15625116, 224445489, 411919798, 35114978, 12997185877, 11945620237, None),
    (15920862, 1177480626, 411926524, 35113133, 411925996, 13513781586, "bicycle;motorcycle"),
]


def compact(record):
    return json.dumps(record, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def compile_case(nodes, ways, relations, row):
    rid, before, via, after, approach, exit_node, exceptions = row
    members, tags = relations[rid]
    assert sorted(members) == sorted([
        ("way", before, "from"), ("node", via, "via"), ("way", after, "to")
    ])
    expected = {"type": "restriction", "restriction": "no_left_turn"}
    if exceptions is not None:
        expected["except"] = exceptions
    assert tags == expected
    # Do not isolate a movement competing with another via-node or via-way
    # restriction at this junction. All transport members must resolve.
    for other_id, (other, _) in relations.items():
        if other_id == rid:
            continue
        for kind, ref, role in other:
            if role == "via":
                assert kind in {"node", "way"}
                assert (ref != via if kind == "node" else via not in ways[ref][0])

    used = [exit_node, via, approach]
    west, cut, east = [nodes[n][0] for n in used]
    assert west < cut < east
    south, north = min(nodes[n][1] for n in used)-1, max(nodes[n][1] for n in used)+1
    policy = {}
    for wid in (before, after):
        refs, attributes = ways[wid]
        assert refs.count(via) == 1 and via in (refs[0], refs[-1])
        policy[wid] = classify(attributes)
        assert not isinstance(policy[wid], str)
    candidates, _ = make_edges(nodes, ways, policy, (west, south, east, north))
    # Include only both directions of each source segment adjacent to via.
    edges = [e for e in candidates if via in (e["from"], e["to"])]
    assert len(edges) == 4
    assert {e["from"] for e in edges} == set(used)
    a, = (e for e in edges if e["from"] == approach and e["to"] == via)
    b, = (e for e in edges if e["from"] == via and e["to"] == exit_node)
    assert (a["way"], b["way"]) == (before, after)
    assert a["flags"] & b["flags"] & BOTH == BOTH
    shards, specs = [], []
    for part, lo, hi, wid, outer in [(1, west, cut, after, exit_node), (2, cut, east, before, approach)]:
        bounds = {"west": lo, "south": south, "east": hi, "north": north}
        spec = {"id": part, "neighbor": 3-part, "profiles": BOTH, "bounds": bounds}
        local_nodes = [{"id": n, "lon_e7": nodes[n][0], "lat_e7": nodes[n][1]} for n in (outer, via)]
        links = [{k: e[k] for k in ("id", "from", "to", "flags", "hw_code")} for e in edges if e["way"] == wid]
        payload = dict(spec, schema=2, snapshot=SNAPSHOT, nodes=local_nodes, edges=links)
        raw = compact(payload)
        specs.append(dict(spec, bytes=len(raw), sha256=sha256(raw).hexdigest()))
        shards.append(payload)
    rule = dict(relation_id=rid, from_edge=a["id"], via_node=via, to_edge=b["id"], tags=tags)
    manifest = dict(schema=2, semantics="directed-via-node-v2", snapshot=SNAPSHOT,
                    portals=[via], shards=specs, turns=[rule])
    return {"manifest": manifest, "payloads": shards, "source": {
        "credit": "© OpenStreetMap contributors, ODbL 1.0; extract via BBBike",
        "pbf_sha256": SHA, "members": members,
        "ways": {str(w): {"refs": ways[w][0], "name": ways[w][1]["name"]} for w in policy}
    }}


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("OSM checks require assertions")
    parser = argparse.ArgumentParser()
    parser.add_argument("input", type=Path, help="directory created by prepare.py")
    parser.add_argument("out", type=Path)
    cfg = parser.parse_args()
    audit = json.loads((cfg.input / "data-audit.json").read_bytes())
    assert audit["sha256"] == SHA and audit["transport_refs"]["status"] == 0
    data = parse_xml(cfg.input / "transport.osm")
    cfg.out.mkdir(parents=True, exist_ok=True)
    for case in CASES:
        sample = compile_case(*data, case)
        raw = json.dumps(sample, indent=2, sort_keys=True, ensure_ascii=False).encode()+b"\n"
        (cfg.out / f"{case[0]}.json").write_bytes(raw)
        print(case[0], len(raw), sha256(raw).hexdigest())
