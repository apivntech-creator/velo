#!/usr/bin/env python3
"""Build a local, deterministic ODbL routing archive. No network, no tiles.
Python 3.12 + osmium 4.4.0. Allow only explicitly pinned PBFs.
"""
import argparse
from collections import Counter, OrderedDict
import hashlib
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED
import osmium as osm
from import_osm import classify, blocked_node

STEP = 250000  # E7 units, 0.025 degrees
MAX_WAY_POINTS = 512
NODE = struct.Struct("<Qii")
RUN = struct.Struct("<HHBHH")
SNAPSHOTS = {
    "saigon": ("https://download.bbbike.org/osm/bbbike/Saigon/Saigon.osm.pbf", 15912924,
               "a53d09ad9fb8f3885206da7c4f9a373e",
               "6f2fc93145966739bdbdcb8d6ddc277aff1b27e29a6cfc4fac45cb40024c4819"),
    "vietnam": ("https://download.geofabrik.de/asia/vietnam/vietnam-261213.osm.pbf", 335640986,
                "81a4a997e6a68ec2426c7ddccca68bd7", "fc36f230256fd4976afb099940aef5ae3c1879baf64dc5993f89847ecfa64c07"),
}


def verify(pbf, area):
    url, size, md5, sha = SNAPSHOTS[area]
    if pbf.stat().st_size != size:
        raise ValueError("unexpected PBF size")
    for alg, expected in (("md5", md5), ("sha256", sha)):
        with pbf.open("rb") as inp:
            actual = hashlib.file_digest(inp, alg).hexdigest()
        if actual != expected:
            raise ValueError("unverified " + alg)
    header = osm.io.Reader(str(pbf)).header()
    date = header.get("osmosis_replication_timestamp")
    if not date or not date.startswith("2026-12-"):
        raise ValueError("missing source timestamp")
    return dict(area=area, url=url, md5=md5, sha256=sha, source_bytes=size, timestamp=date,
                license="https://opendatacommons.org/licenses/odbl/1-0/",
                attribution="© OpenStreetMap contributors https://www.openstreetmap.org/copyright")


def restriction_mask(tags):
    keys = {k for k in tags if k.startswith("restriction")}
    if tags.get("type") != "restriction" or not keys or keys - {"restriction", "restriction:conditional"}:
        return 5
    modes = {part.strip() for part in tags.get("except", "").split(";")}
    if "bicycle" in modes and not any(k.startswith("except:") for k in tags):
        return 0
    return 4


def exclusions(path, stats):
    # Whole-way exclusion for affected profiles, including conditional and
    # via-way restrictions. Generic restrictions don't apply to pedestrians.
    # Only an unambiguous, unconditional bicycle exception removes that bit.
    ways, nodes = {}, {}
    for r in osm.FileProcessor(path, osm.osm.RELATION):
        tags = dict(r.tags)
        if not (tags.get("type", "").startswith("restriction") or
                any(k.startswith("restriction") for k in tags)):
            continue
        stats["restrictions"] += 1
        if any("conditional" in k for k in tags):
            stats["conditional_relations"] += 1
        if any(m.role == "via" and m.type == "w" for m in r.members):
            stats["via_way_relations"] += 1
        mask = restriction_mask(tags)
        stats["blocking_mask_" + str(mask)] += 1
        if not mask:
            continue
        for m in r.members:
            if m.type == "w":
                ways[m.ref] = ways.get(m.ref, 0) | mask
            elif m.type == "n":
                nodes[m.ref] = nodes.get(m.ref, 0) | mask
            else:
                raise ValueError("unsupported nested restriction")
    stats["restriction_ways"] = len(ways)
    stats["restriction_nodes"] = len(nodes)
    for n in osm.FileProcessor(path, osm.osm.NODE).with_filter(osm.filter.EmptyTagFilter()):
        tags = dict(n.tags)
        if blocked_node(tags) or "locked" in tags or tags.get("highway") in ("construction", "proposed"):
            nodes[n.id] = 5
    stats["blocked_nodes"] = len(nodes)
    return ways, nodes


class Cells:
    def __init__(self, root):
        self.root, self.buffers = root, OrderedDict()

    def put(self, key, payload):
        if key not in self.buffers:
            if len(self.buffers) >= 128:
                self.buffers.popitem(last=False)[1].close()
            path = self.root / ("%d_%d" % key)
            handle = path.open("ab")
            if not handle.tell():
                handle.write(struct.pack("<4sHH", b"VR01", *key))
            self.buffers[key] = handle
        self.buffers.move_to_end(key)
        self.buffers[key].write(payload)

    def close(self):
        for stream in self.buffers.values():
            stream.close()


def roadpolicy(tags):
    if tags.get("motorroad") == "yes" or "access:conditional" in tags:
        return "motor_or_conditional"
    if tags.get("highway") == "service" and tags.get("service") not in (None, "alley"):
        return "special_service"
    if any(k in tags for k in ("locked", "u_turn", "no_u_turn", "vehicle:forward", "vehicle:backward")):
        return "unsupported_direction"
    # Motor traffic and parking-only rules don't grant bicycle access.
    # All broader access, vehicle, foot, bicycle and ambiguous conditions
    # continue through the conservative classifier unchanged.
    if any("conditional" in k or k.startswith("oneway:") for k in tags):
        motor = {"motorcycle", "motorcar", "motor_vehicle", "moped", "mofa", "hgv", "bus", "psv", "parking"}
        tags = {k: v for k, v in tags.items()
                if not (k.split(":")[0] in motor and k.endswith(":conditional"))
                and not (k.startswith("oneway:") and k[7:] in motor)}
    return classify(tags)


def compile_ways(path, cells, stats):
    excluded, blocked = exclusions(path, stats)
    print("exclusions", dict(stats), flush=True)
    ways = (osm.FileProcessor(path, osm.osm.WAY | osm.osm.NODE)
            .with_locations("sparse_mem_array")
            .with_filter(osm.filter.EntityFilter(osm.osm.WAY))
            .with_filter(osm.filter.KeyFilter("highway")))
    for way in ways:
        stats["highways"] += 1
        if stats["highways"] % 250000 == 0:
            print("highways", stats["highways"], "segments", stats["segments"], flush=True)
        way_mask = excluded.get(way.id, 0)
        if way_mask == 5:
            stats["excluded_relation_way"] += 1
            continue
        tags = dict(way.tags)
        policy = roadpolicy(tags)
        if isinstance(policy, str):
            stats["skip_" + policy] += 1
            continue
        forward, backward, flags, hw = policy
        forward &= ~way_mask
        backward &= ~way_mask
        if not forward and not backward:
            stats["excluded_relation_way"] += 1
            continue
        name = (tags.get("name:vi") or tags.get("name") or "")[:120].encode()
        refs = []
        for n in way.nodes:
            if not n.location.valid():
                stats["missing_refs"] += 1
                refs = []
                break
            refs.append((n.ref, n.location.x, n.location.y))
        if len(refs) < 2:
            continue
        # One cell owns an entire consecutive segment and both of its
        # permitted directions. Repeat its endpoint ID at the next cell.
        run = []
        owner = None
        fwd = rev = 0
        def flush():
            if len(run) >= 2:
                payload = RUN.pack(fwd, rev, hw, len(name), len(run)) + name
                cells.put(owner, payload+b"".join(NODE.pack(*n) for n in run))

        for p, q in zip(refs, refs[1:]):
            pid, x, y = p
            qid, u, v = q
            key = (x // STEP, y // STEP)
            # The 0.012° query halo covers the largest accepted segment.
            dx, dy = abs(u-x), abs(v-y)
            allow = ~(blocked.get(pid, 0) | blocked.get(qid, 0))
            f = forward & allow
            b = backward & allow
            if not (f | b) or pid == qid or max(dx, dy) > 119999 or max(dx, dy) < 12:
                flush()
                run = []
                stats["skipped_segments"] += 1
                continue
            fm, bm = (f | flags if f else 0), (b | flags if b else 0)
            if owner != key or len(run) == MAX_WAY_POINTS or fm != fwd or bm != rev:
                flush()
                run = []
            owner = key
            fwd, rev = fm, bm
            if not run:
                run.append(p)
            run.append(q)
            stats["segments"] += 1
            stats["walk_links"] += (f & 1) + (b & 1)
            stats["bike_links"] += ((f & 4) + (b & 4)) // 4
            if key != (u // STEP, v // STEP):
                stats["boundary_segments"] += 1
        flush()
    if stats["missing_refs"]:
        raise ValueError("missing eligible way geometry")
    if not stats["walk_links"] or not stats["bike_links"]:
        raise ValueError("both profiles required")


def build(area, pbf, output):
    info = verify(pbf, area)
    print(info, flush=True)
    counts = Counter()
    with TemporaryDirectory(dir=output.parent) as scratch:
        cells = Cells(Path(scratch))
        try:
            compile_ways(str(pbf), cells, counts)
        finally:
            cells.close()
        counts["max_inflated_cell"] = 0
        with ZipFile(output, "x", compression=ZIP_DEFLATED) as arc:
            def write(key, data):
                item = ZipInfo(key, (2026, 1, 1, 0, 0, 0))
                item.compress_type = ZIP_DEFLATED
                arc.writestr(item, data)
            for cell in sorted(Path(scratch).iterdir()):
                n = cell.stat().st_size
                if n > 8*1024**2:
                    raise ValueError("cell too dense: "+cell.name)
                counts["max_inflated_cell"] = max(counts["max_inflated_cell"], n)
                counts["inflated_bytes"] += n
                counts["cells"] += 1
                write("roads/"+cell.name, cell.read_bytes())
            catalog = dict(schema=1, policy="conservative-profile-v2", step_e7=STEP, data=info, counts=counts)
            write("catalog.json", json.dumps(catalog, sort_keys=True, ensure_ascii=False).encode())
    with output.open("rb") as inp:
        print("archive", output.stat().st_size, hashlib.file_digest(inp, "sha256").hexdigest())
    print(json.dumps(catalog, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("area", choices=SNAPSHOTS)
    parser.add_argument("pbf", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.area, args.pbf, args.output)
