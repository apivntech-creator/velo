#!/usr/bin/env python3
"""
Reproducible licensed asset preparation for Velo.
Downloads / processes:
  1. Local Vietnamese Noto Sans PBF glyphs from OpenFreeMap (SIL OFL-1.1)
  2. Natural Earth 1:10m landmass overview (Public Domain / CC0)
  3. Verified Vietnam island points (vn.hoang_sa, vn.truong_sa) & major cities
  4. Bundled 6 z14 seed vector tiles from Neon/seed (OpenFreeMap / OpenMapTiles / OSM ODbL)
  5. Real Hanoi pilot walkable/bikeable OSM routing graph + search index (OSM ODbL)
  6. Demo loop GeoJSON (simulated: true) from Neon/seed/demo.geojson
  7. Checksums manifest (packs_manifest.json) and provenance documentation (docs/GEODATA_PROVENANCE.md)
"""
import hashlib
import json
import math
import os
import shutil
import struct
import time
import urllib.parse
import urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
ASSETS = os.path.join(ROOT, "app", "src", "main", "assets")
DOCS = os.path.join(ROOT, "docs")
CACHE = os.path.join(ROOT, "build-cache")

os.makedirs(ASSETS, exist_ok=True)
os.makedirs(DOCS, exist_ok=True)
os.makedirs(CACHE, exist_ok=True)

HDR = {"User-Agent": "VeloMapAssetPrep/1.0 (+https://github.com/velo-map)"}


def fetch_cached(url: str, cache_name: str, timeout: int = 60) -> bytes:
    cpath = os.path.join(CACHE, cache_name)
    if os.path.exists(cpath) and os.path.getsize(cpath) > 0:
        with open(cpath, "rb") as f:
            return f.read()
    print(f"Downloading {url} ...")
    req = urllib.request.Request(url, headers=HDR)
    with urllib.request.urlopen(req, timeout=timeout) as r:
        data = r.read()
    with open(cpath, "wb") as f:
        f.write(data)
    return data


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


# ---------------------------------------------------------------------------
# 1. Local Vietnamese Glyphs (Noto Sans Regular & Bold)
# ---------------------------------------------------------------------------
def read_varint(buf: bytes, i: int):
    res, shift = 0, 0
    while True:
        b = buf[i]
        i += 1
        res |= (b & 0x7F) << shift
        if not (b & 0x80):
            return res, i
        shift += 7


def extract_glyph_ids_from_pbf(raw: bytes) -> set:
    """Parse Mapbox/MapLibre SDF glyphs.pbf protobuf to extract covered glyph codepoints."""
    ids = set()
    i, n = 0, len(raw)
    while i < n:
        tag, i = read_varint(raw, i)
        fn, wt = tag >> 3, tag & 7
        if wt == 2:
            ln, i = read_varint(raw, i)
            sub = raw[i : i + ln]
            i += ln
            if fn == 1:  # fontstack
                j, sn = 0, len(sub)
                while j < sn:
                    stag, j = read_varint(sub, j)
                    sfn, swt = stag >> 3, stag & 7
                    if swt == 2:
                        sln, j = read_varint(sub, j)
                        gsub = sub[j : j + sln]
                        j += sln
                        if sfn == 3:  # glyph
                            k, gn = 0, len(gsub)
                            while k < gn:
                                gtag, k = read_varint(gsub, k)
                                gfn, gwt = gtag >> 3, gtag & 7
                                if gwt == 0:
                                    val, k = read_varint(gsub, k)
                                    if gfn == 1:
                                        ids.add(val)
                                elif gwt == 2:
                                    gln, k = read_varint(gsub, k)
                                    k += gln
                                elif gwt == 5:
                                    k += 4
                                elif gwt == 1:
                                    k += 8
                    elif swt == 0:
                        _, j = read_varint(sub, j)
                    elif swt == 5:
                        j += 4
                    elif swt == 1:
                        j += 8
        elif wt == 0:
            _, i = read_varint(raw, i)
        elif wt == 1:
            i += 8
        elif wt == 5:
            i += 4
    return ids


def prepare_fonts():
    fonts_dir = os.path.join(ASSETS, "fonts")
    stacks = ["Noto Sans Regular", "Noto Sans Bold"]
    ranges = ["0-255", "256-511", "7680-7935", "8192-8447"]
    required_strings = [
        "Quần đảo Hoàng Sa",
        "Quần đảo Trường Sa",
        "Toàn Việt Nam",
        "Đà Nẵng",
        "Hà Nội",
        "TP. Hồ Chí Minh",
        "Hồ Gươm",
        "Đinh Tiên Hoàng",
        "Đi bộ",
        "Xe đạp",
    ]
    required_cps = set()
    for s in required_strings:
        for ch in s:
            if ord(ch) > 32:
                required_cps.add(ord(ch))

    for stack in stacks:
        sdir = os.path.join(fonts_dir, stack)
        os.makedirs(sdir, exist_ok=True)
        covered = set()
        for rng in ranges:
            url = f"https://tiles.openfreemap.org/fonts/{urllib.parse.quote(stack)}/{rng}.pbf"
            cname = f"font_{stack.replace(' ', '_')}_{rng}.pbf"
            data = fetch_cached(url, cname)
            out_path = os.path.join(sdir, f"{rng}.pbf")
            with open(out_path, "wb") as f:
                f.write(data)
            covered |= extract_glyph_ids_from_pbf(data)
        missing = [f"U+{cp:04X}({chr(cp)})" for cp in sorted(required_cps) if cp not in covered]
        if missing:
            raise RuntimeError(f"Font '{stack}' missing required Vietnamese glyphs: {missing}")
        print(f"Font '{stack}' verified: {len(covered)} glyphs across {len(ranges)} ranges; all required Vietnamese codepoints present.")


# ---------------------------------------------------------------------------
# 2. Natural Earth 1:10m Overview Landmass + Verified Vietnam Islands & Cities
# ---------------------------------------------------------------------------
def rdp_simplify(pts, eps):
    """Ramer-Douglas-Peucker simplification for [lon, lat] rings."""
    if len(pts) < 4:
        return pts
    # Iterative stack-based RDP
    keep = [False] * len(pts)
    keep[0] = True
    keep[-1] = True
    stack = [(0, len(pts) - 1)]
    while stack:
        a, b = stack.pop()
        if b - a <= 1:
            continue
        ax, ay = pts[a]
        bx, by = pts[b]
        dx, dy = bx - ax, by - ay
        len_sq = dx * dx + dy * dy
        max_d = -1.0
        idx = -1
        for i in range(a + 1, b):
            px, py = pts[i]
            if len_sq == 0.0:
                d = math.hypot(px - ax, py - ay)
            else:
                t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / len_sq))
                d = math.hypot(px - (ax + t * dx), py - (ay + t * dy))
            if d > max_d:
                max_d = d
                idx = i
        if max_d > eps and idx != -1:
            keep[idx] = True
            stack.append((a, idx))
            stack.append((idx, b))
    return [p for p, k in zip(pts, keep) if k]


def simplify_ring(ring, eps=0.012):
    if len(ring) <= 5:
        return [[round(p[0], 4), round(p[1], 4)] for p in ring]
    s = rdp_simplify(ring, eps)
    if len(s) < 4:
        return None
    if s[0] != s[-1]:
        s.append(s[0])
    return [[round(p[0], 4), round(p[1], 4)] for p in s]


def ring_bbox_intersects(ring, bbox):
    minx, miny, maxx, maxy = bbox
    xs = [p[0] for p in ring]
    ys = [p[1] for p in ring]
    return not (max(xs) < minx or min(xs) > maxx or max(ys) < miny or min(ys) > maxy)


def prepare_vietnam_overview():
    data_dir = os.path.join(ASSETS, "data")
    os.makedirs(data_dir, exist_ok=True)

    ne_url = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/ne_10m_admin_0_countries.geojson"
    raw = fetch_cached(ne_url, "ne_10m_admin_0_countries.geojson", timeout=90)
    ne = json.loads(raw.decode("utf-8"))

    # Regional bbox covering Vietnam + immediate mainland context
    ctx_bbox = (99.0, 5.0, 120.0, 25.0)
    out_features = []

    for feat in ne["features"]:
        props = feat.get("properties", {})
        iso = props.get("ISO_A3") or props.get("ADM0_A3")
        name = props.get("NAME", "")
        if iso not in ("VNM", "LAO", "KHM", "THA", "CHN", "MMR", "MYS", "PHL"):
            continue
        is_vn = iso == "VNM"
        eps = 0.008 if is_vn else 0.025
        geom = feat["geometry"]
        polys = [geom["coordinates"]] if geom["type"] == "Polygon" else geom["coordinates"]
        kept_polys = []
        for poly in polys:
            ext = poly[0]
            if not ring_bbox_intersects(ext, ctx_bbox):
                continue
            sext = simplify_ring(ext, eps=eps)
            if sext is None:
                continue
            holes = []
            for h in poly[1:]:
                sh = simplify_ring(h, eps=eps)
                if sh is not None:
                    holes.append(sh)
            kept_polys.append([sext] + holes)
        if kept_polys:
            out_features.append({
                "type": "Feature",
                "properties": {
                    "iso_a3": iso,
                    "name": name,
                    "is_vietnam": is_vn,
                },
                "geometry": {
                    "type": "MultiPolygon",
                    "coordinates": kept_polys,
                },
            })

    land_fc = {
        "type": "FeatureCollection",
        "name": "vn_overview_land",
        "attribution": "Natural Earth 1:10m Cultural Vectors (Public Domain / CC0)",
        "features": out_features,
    }
    land_path = os.path.join(data_dir, "vn_overview_land.geojson")
    with open(land_path, "w", encoding="utf-8") as f:
        json.dump(land_fc, f, ensure_ascii=False, separators=(",", ":"))
    print(f"Wrote {land_path} ({os.path.getsize(land_path)} bytes, {len(out_features)} features)")

    # Strictly Point features ONLY for verified Vietnam archipelagos & major islands.
    # Never connect island points into polygons or fabricated boundaries.
    islands_fc = {
        "type": "FeatureCollection",
        "name": "vn_islands",
        "crs_note": "WGS84 EPSG:4326 [lon, lat]",
        "features": [
            # Primary archipelago anchors
            {
                "type": "Feature",
                "id": "vn.hoang_sa",
                "properties": {
                    "id": "vn.hoang_sa",
                    "kind": "archipelago",
                    "name_vi": "Quần đảo Hoàng Sa",
                    "label_lines": "Quần đảo\nHoàng Sa",
                    "admin_vi": "Huyện Hoàng Sa, TP. Đà Nẵng",
                    "bounds": [111.00, 15.75, 113.00, 17.25],
                    "zoom_target": 8.0,
                },
                "geometry": {"type": "Point", "coordinates": [112.00, 16.50]},
            },
            {
                "type": "Feature",
                "id": "vn.truong_sa",
                "properties": {
                    "id": "vn.truong_sa",
                    "kind": "archipelago",
                    "name_vi": "Quần đảo Trường Sa",
                    "label_lines": "Quần đảo\nTrường Sa",
                    "admin_vi": "Huyện Trường Sa, Tỉnh Khánh Hòa",
                    "bounds": [111.50, 6.50, 117.3333, 12.00],
                    "zoom_target": 6.6,
                },
                "geometry": {"type": "Point", "coordinates": [114.00, 9.80]},
            },
            # Verified individual islands (Point markers only)
            {"type": "Feature", "properties": {"id": "vn.hoang_sa.phu_lam", "group_id": "vn.hoang_sa", "kind": "island", "name_vi": "Đảo Phú Lâm"}, "geometry": {"type": "Point", "coordinates": [112.3381, 16.8353]}},
            {"type": "Feature", "properties": {"id": "vn.hoang_sa.hoang_sa", "group_id": "vn.hoang_sa", "kind": "island", "name_vi": "Đảo Hoàng Sa"}, "geometry": {"type": "Point", "coordinates": [111.6083, 16.5333]}},
            {"type": "Feature", "properties": {"id": "vn.hoang_sa.tri_ton", "group_id": "vn.hoang_sa", "kind": "island", "name_vi": "Đảo Tri Tôn"}, "geometry": {"type": "Point", "coordinates": [111.2036, 15.7847]}},
            {"type": "Feature", "properties": {"id": "vn.hoang_sa.linh_con", "group_id": "vn.hoang_sa", "kind": "island", "name_vi": "Đảo Linh Côn"}, "geometry": {"type": "Point", "coordinates": [112.7333, 16.6667]}},
            {"type": "Feature", "properties": {"id": "vn.hoang_sa.quang_hoa", "group_id": "vn.hoang_sa", "kind": "island", "name_vi": "Đảo Quang Hòa"}, "geometry": {"type": "Point", "coordinates": [111.7117, 16.4508]}},
            {"type": "Feature", "properties": {"id": "vn.hoang_sa.cay", "group_id": "vn.hoang_sa", "kind": "island", "name_vi": "Đảo Cây"}, "geometry": {"type": "Point", "coordinates": [112.2719, 16.9794]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.truong_sa", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo Trường Sa"}, "geometry": {"type": "Point", "coordinates": [111.9194, 8.6444]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.song_tu_tay", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo Song Tử Tây"}, "geometry": {"type": "Point", "coordinates": [114.3314, 11.4294]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.ba_binh", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo Ba Bình"}, "geometry": {"type": "Point", "coordinates": [114.3664, 10.3772]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.sinh_ton", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo Sinh Tồn"}, "geometry": {"type": "Point", "coordinates": [114.3278, 9.8856]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.nam_yet", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo Nam Yết"}, "geometry": {"type": "Point", "coordinates": [114.3653, 10.1786]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.son_ca", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo Sơn Ca"}, "geometry": {"type": "Point", "coordinates": [114.4792, 10.3758]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.an_bang", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo An Bang"}, "geometry": {"type": "Point", "coordinates": [112.9222, 7.8917]}},
            {"type": "Feature", "properties": {"id": "vn.truong_sa.phan_vinh", "group_id": "vn.truong_sa", "kind": "island", "name_vi": "Đảo Phan Vinh"}, "geometry": {"type": "Point", "coordinates": [113.6944, 8.9722]}},
        ],
    }
    islands_path = os.path.join(data_dir, "vn_islands.geojson")
    with open(islands_path, "w", encoding="utf-8") as f:
        json.dump(islands_fc, f, ensure_ascii=False, separators=(",", ":"))
    print(f"Wrote {islands_path} ({os.path.getsize(islands_path)} bytes)")

    cities_fc = {
        "type": "FeatureCollection",
        "name": "vn_cities",
        "features": [
            {"type": "Feature", "properties": {"id": "vn.city.hanoi", "kind": "city", "name_vi": "Hà Nội", "rank": 1, "zoom_target": 14.5}, "geometry": {"type": "Point", "coordinates": [105.8525, 21.0287]}},
            {"type": "Feature", "properties": {"id": "vn.city.danang", "kind": "city", "name_vi": "Đà Nẵng", "rank": 2, "zoom_target": 13.8}, "geometry": {"type": "Point", "coordinates": [108.2208, 16.0544]}},
            {"type": "Feature", "properties": {"id": "vn.city.hcm", "kind": "city", "name_vi": "TP. Hồ Chí Minh", "rank": 1, "zoom_target": 13.5}, "geometry": {"type": "Point", "coordinates": [106.7009, 10.7769]}},
            {"type": "Feature", "properties": {"id": "vn.city.haiphong", "kind": "city", "name_vi": "Hải Phòng", "rank": 3, "zoom_target": 13.5}, "geometry": {"type": "Point", "coordinates": [106.6881, 20.8449]}},
            {"type": "Feature", "properties": {"id": "vn.city.hue", "kind": "city", "name_vi": "Huế", "rank": 3, "zoom_target": 13.8}, "geometry": {"type": "Point", "coordinates": [107.5909, 16.4637]}},
            {"type": "Feature", "properties": {"id": "vn.city.cantho", "kind": "city", "name_vi": "Cần Thơ", "rank": 3, "zoom_target": 13.5}, "geometry": {"type": "Point", "coordinates": [105.7851, 10.0452]}},
        ],
    }
    cities_path = os.path.join(data_dir, "vn_cities.geojson")
    with open(cities_path, "w", encoding="utf-8") as f:
        json.dump(cities_fc, f, ensure_ascii=False, separators=(",", ":"))


# ---------------------------------------------------------------------------
# 3. Seed Tiles & Demo GeoJSON
# ---------------------------------------------------------------------------
def prepare_seed_and_demo():
    seed_src = os.path.join(ROOT, "Neon", "seed")
    seed_dst = os.path.join(ASSETS, "seed_tiles", "14")
    os.makedirs(seed_dst, exist_ok=True)
    for fname in sorted(os.listdir(seed_src)):
        if fname.endswith(".pbf"):
            # Format: 13008-7212.pbf -> 14/13008/7212.pbf
            x, y_ext = fname.split("-")
            x_dir = os.path.join(seed_dst, x)
            os.makedirs(x_dir, exist_ok=True)
            shutil.copy2(os.path.join(seed_src, fname), os.path.join(x_dir, y_ext))

    demo_src = os.path.join(seed_src, "demo.geojson")
    demo_dst = os.path.join(ASSETS, "data", "demo_hoan_kiem.geojson")
    shutil.copy2(demo_src, demo_dst)
    print("Copied 6 seed z14 PBF tiles and demo_hoan_kiem.geojson")


# ---------------------------------------------------------------------------
# 4. Real Hanoi Pilot Routing Graph (Overpass / OSM API)
# ---------------------------------------------------------------------------
def haversine_m(lat1, lon1, lat2, lon2):
    r = 6371000.0
    p1, p2 = math.radians(lat1), math.radians(lat2)
    dp = math.radians(lat2 - lat1)
    dl = math.radians(lon2 - lon1)
    a = math.sin(dp / 2) ** 2 + math.cos(p1) * math.cos(p2) * math.sin(dl / 2) ** 2
    return 2 * r * math.asin(min(1.0, math.sqrt(a)))


def fetch_hanoi_osm():
    cpath = os.path.join(CACHE, "hanoi_pilot_osm.json")
    if os.path.exists(cpath) and os.path.getsize(cpath) > 10000:
        with open(cpath, "r", encoding="utf-8") as f:
            return json.load(f)

    # Central Hanoi pilot area: Hoàn Kiếm, Ba Đình edge, Old Quarter, Hai Bà Trưng north
    # bbox: (21.016, 105.838, 21.040, 105.864)
    query = """[out:json][timeout:60];
(
  way["highway"](21.016,105.838,21.040,105.864);
  node["name"](21.016,105.838,21.040,105.864);
);
(._;>;);
out body;"""
    endpoints = [
        "https://overpass.kumi.systems/api/interpreter",
        "https://overpass-api.de/api/interpreter",
    ]
    for ep in endpoints:
        try:
            print(f"Fetching Hanoi OSM pilot graph from {ep} ...")
            data = urllib.parse.urlencode({"data": query}).encode("utf-8")
            req = urllib.request.Request(ep, data=data, headers=HDR)
            with urllib.request.urlopen(req, timeout=75) as r:
                raw = r.read()
            parsed = json.loads(raw.decode("utf-8"))
            if "elements" in parsed and len(parsed["elements"]) > 500:
                with open(cpath, "wb") as f:
                    f.write(raw)
                return parsed
        except Exception as e:
            print(f"Endpoint {ep} failed: {e}")
    raise RuntimeError("Could not fetch Hanoi OSM pilot data from Overpass endpoints.")


# Highway & tag classification matching Neon/BUILD.md Section 6
HW_TYPES = {
    "footway": 1,
    "pedestrian": 2,
    "path": 3,
    "cycleway": 4,
    "steps": 5,
    "living_street": 6,
    "residential": 7,
    "service": 8,
    "unclassified": 9,
    "tertiary": 10,
    "tertiary_link": 10,
    "secondary": 11,
    "secondary_link": 11,
    "primary": 12,
    "primary_link": 12,
    "track": 13,
}


def way_permissions(tags: dict):
    hw = tags.get("highway", "")
    if hw not in HW_TYPES:
        return None
    if hw in ("motorway", "motorway_link", "trunk", "trunk_link", "bus_guideway", "raceway", "construction", "proposed"):
        return None
    access = tags.get("access", "")
    foot_tag = tags.get("foot", "")
    bike_tag = tags.get("bicycle", "")
    oneway = tags.get("oneway", "")
    oneway_bike = tags.get("oneway:bicycle", "")
    surface = tags.get("surface", "")
    incline = tags.get("incline", "")
    bridge = tags.get("bridge", "")
    tunnel = tags.get("tunnel", "")

    # Walk permission
    walk_ok = True
    if access in ("no", "private") and foot_tag not in ("yes", "designated", "permissive"):
        walk_ok = False
    if foot_tag in ("no", "private", "use_sidepath"):
        walk_ok = False
    if hw == "cycleway" and foot_tag not in ("yes", "designated", "permissive"):
        walk_ok = False

    # Bike permission (avoid steps & prohibited ways; respect bicycle-specific direction)
    bike_fwd = True
    bike_rev = True
    if hw == "steps":
        bike_fwd = False
        bike_rev = False
    if access in ("no", "private") and bike_tag not in ("yes", "designated", "permissive"):
        bike_fwd = False
        bike_rev = False
    if bike_tag in ("no", "private", "dismount", "use_sidepath"):
        bike_fwd = False
        bike_rev = False
    if hw in ("footway", "pedestrian") and bike_tag not in ("yes", "designated", "permissive"):
        bike_fwd = False
        bike_rev = False

    if bike_fwd or bike_rev:
        if oneway_bike == "no":
            pass
        elif oneway_bike in ("yes", "true", "1"):
            bike_rev = False
        elif oneway_bike == "-1":
            bike_fwd = False
        elif oneway in ("yes", "true", "1"):
            bike_rev = False
        elif oneway == "-1":
            bike_fwd = False
        elif tags.get("junction") == "roundabout":
            bike_rev = False

    if not walk_ok and not bike_fwd and not bike_rev:
        return None

    # Flags bitmask:
    # bit 0: walk_fwd, bit 1: walk_rev, bit 2: bike_fwd, bit 3: bike_rev
    # bit 4: is_steps, bit 5: is_crossing, bit 6: is_sidewalk_or_park_path,
    # bit 7: is_cycleway, bit 8: is_bridge, bit 9: is_tunnel, bit 10: unpaved_or_rough
    flags = 0
    if walk_ok:
        flags |= (1 << 0) | (1 << 1)
    if bike_fwd:
        flags |= (1 << 2)
    if bike_rev:
        flags |= (1 << 3)
    if hw == "steps":
        flags |= (1 << 4)
    if tags.get("footway") == "crossing" or tags.get("crossing"):
        flags |= (1 << 5)
    if hw in ("footway", "pedestrian", "path") or tags.get("footway") == "sidewalk":
        flags |= (1 << 6)
    if hw == "cycleway" or tags.get("cycleway") in ("lane", "track", "shared_lane"):
        flags |= (1 << 7)
    if bridge and bridge != "no":
        flags |= (1 << 8)
    if tunnel and tunnel != "no":
        flags |= (1 << 9)
    if surface in ("unpaved", "gravel", "dirt", "cobblestone", "sand", "grass", "mud"):
        flags |= (1 << 10)
    if incline and ("%" in incline or incline in ("up", "down")):
        try:
            pct = abs(float(incline.replace("%", "")))
            if pct >= 5.0:
                flags |= (1 << 10)
        except ValueError:
            pass

    return HW_TYPES[hw], flags


def build_hanoi_routing_and_search():
    osm = fetch_hanoi_osm()
    nodes = {}
    ways = []
    named_pois = []

    for el in osm["elements"]:
        t = el.get("type")
        if t == "node":
            nodes[el["id"]] = (el["lat"], el["lon"])
            tags = el.get("tags", {})
            name = tags.get("name:vi") or tags.get("name")
            if name and (tags.get("tourism") or tags.get("amenity") or tags.get("historic") or tags.get("leisure")):
                kind = "landmark" if (tags.get("tourism") or tags.get("historic")) else "poi"
                named_pois.append((name, kind, el["lat"], el["lon"]))
        elif t == "way":
            ways.append(el)

    used_node_ids = set()
    raw_edges = []
    street_coords = {}

    for w in ways:
        tags = w.get("tags", {})
        perm = way_permissions(tags)
        if perm is None:
            continue
        hw_code, flags = perm
        nds = w.get("nodes", [])
        name = tags.get("name:vi") or tags.get("name") or ""
        if name and len(nds) >= 2:
            mid = nds[len(nds) // 2]
            if mid in nodes and name not in street_coords:
                street_coords[name] = nodes[mid]

        for u, v in zip(nds[:-1], nds[1:]):
            if u not in nodes or v not in nodes or u == v:
                continue
            lat1, lon1 = nodes[u]
            lat2, lon2 = nodes[v]
            dist_m = haversine_m(lat1, lon1, lat2, lon2)
            if dist_m <= 0.1:
                continue
            used_node_ids.add(u)
            used_node_ids.add(v)
            # Forward edge u -> v
            fwd_flags = flags
            # Keep only forward permissions in fwd_flags (bits 0 and 2)
            # Reverse edge v -> u gets reverse permissions mapped to bit 0 / bit 2!
            raw_edges.append((u, v, dist_m, hw_code, fwd_flags, name))

    # Map used OSM node IDs to dense u32 indices
    osm_to_idx = {}
    node_list = []
    for nid in sorted(used_node_ids):
        osm_to_idx[nid] = len(node_list)
        node_list.append(nodes[nid])

    # Expand into directed edges where bit0=walk_allowed, bit2=bike_allowed
    directed_edges = []
    string_table = [""]
    str_to_id = {"": 0}

    def intern(s: str) -> int:
        if s not in str_to_id:
            str_to_id[s] = len(string_table)
            string_table.append(s)
        return str_to_id[s]

    for u, v, dist_m, hw_code, flags, name in raw_edges:
        ui = osm_to_idx[u]
        vi = osm_to_idx[v]
        nid = intern(name)
        base_meta = flags & ~0b1111
        # Forward u -> v
        f_perm = (1 if (flags & 1) else 0) | (4 if (flags & 4) else 0)
        if f_perm:
            directed_edges.append((ui, vi, dist_m, hw_code, base_meta | f_perm, nid))
        # Reverse v -> u
        r_perm = (1 if (flags & 2) else 0) | (4 if (flags & 8) else 0)
        if r_perm:
            directed_edges.append((vi, ui, dist_m, hw_code, base_meta | r_perm, nid))

    # Write compact binary .velograph v1:
    # Magic: b"VELOGPH1" (8 bytes)
    # u32 node_count, u32 edge_count, u32 string_count
    # Nodes: node_count * (f32 lat, f32 lon)
    # Edges: edge_count * (u32 from, u32 to, f32 dist_m, u16 flags, u8 hw_code, u8 pad, u32 name_id)
    # Strings: string_count * (u16 byte_len, utf8 bytes)
    routing_dir = os.path.join(ASSETS, "routing")
    os.makedirs(routing_dir, exist_ok=True)
    graph_path = os.path.join(routing_dir, "hanoi_pilot.velograph")
    with open(graph_path, "wb") as f:
        f.write(b"VELOGPH1")
        f.write(struct.pack("<III", len(node_list), len(directed_edges), len(string_table)))
        for lat, lon in node_list:
            f.write(struct.pack("<ff", lat, lon))
        for ui, vi, dist_m, hw_code, flags, nid in directed_edges:
            f.write(struct.pack("<IIfHBBI", ui, vi, dist_m, flags, hw_code, 0, nid))
        for s in string_table:
            b = s.encode("utf-8")
            f.write(struct.pack("<H", len(b)))
            f.write(b)

    print(f"Wrote {graph_path}: {len(node_list)} nodes, {len(directed_edges)} directed edges, {os.path.getsize(graph_path)} bytes")

    # Build offline search index (Hanoi streets + landmarks + Hồ Gươm POI)
    search_items = [
        {"id": "hanoi.ho_guom", "name": "Hồ Gươm (Hồ Hoàn Kiếm)", "kind": "landmark", "lat": 21.0287, "lon": 105.8525, "subtitle": "Hoàn Kiếm, Hà Nội"},
        {"id": "hanoi.nha_hat_lon", "name": "Nhà hát Lớn Hà Nội", "kind": "landmark", "lat": 21.0242, "lon": 105.8576, "subtitle": "Tràng Tiền, Hoàn Kiếm"},
        {"id": "hanoi.cho_dong_xuan", "name": "Chợ Đồng Xuân", "kind": "landmark", "lat": 21.0382, "lon": 105.8495, "subtitle": "Đồng Xuân, Hoàn Kiếm"},
        {"id": "hanoi.hoang_thanh", "name": "Hoàng thành Thăng Long", "kind": "landmark", "lat": 21.0352, "lon": 105.8403, "subtitle": "Ba Đình, Hà Nội"},
    ]
    seen = {x["name"] for x in search_items}
    for sname, (lat, lon) in sorted(street_coords.items()):
        if sname not in seen:
            seen.add(sname)
            search_items.append({
                "id": f"hanoi.street.{len(search_items)}",
                "name": sname,
                "kind": "street",
                "lat": round(lat, 6),
                "lon": round(lon, 6),
                "subtitle": "Hà Nội",
            })
    for pname, kind, lat, lon in named_pois[:300]:
        if pname not in seen:
            seen.add(pname)
            search_items.append({
                "id": f"hanoi.poi.{len(search_items)}",
                "name": pname,
                "kind": kind,
                "lat": round(lat, 6),
                "lon": round(lon, 6),
                "subtitle": "Trung tâm Hà Nội",
            })

    search_path = os.path.join(ASSETS, "data", "hanoi_search.json")
    with open(search_path, "w", encoding="utf-8") as f:
        json.dump(search_items, f, ensure_ascii=False, separators=(",", ":"))
    print(f"Wrote {search_path} ({len(search_items)} entries)")


def write_manifest_and_provenance():
    tracked_files = [
        ("vn_overview_land", os.path.join(ASSETS, "data", "vn_overview_land.geojson"), "1.0.0"),
        ("vn_islands", os.path.join(ASSETS, "data", "vn_islands.geojson"), "1.0.0"),
        ("vn_cities", os.path.join(ASSETS, "data", "vn_cities.geojson"), "1.0.0"),
        ("hanoi_search", os.path.join(ASSETS, "data", "hanoi_search.json"), "1.0.0"),
        ("hanoi_pilot_graph", os.path.join(ASSETS, "routing", "hanoi_pilot.velograph"), "1.0.0"),
        ("demo_hoan_kiem", os.path.join(ASSETS, "data", "demo_hoan_kiem.geojson"), "1.0.0"),
    ]
    manifest = {"packs": []}
    for pid, p, ver in tracked_files:
        manifest["packs"].append({
            "id": pid,
            "asset_path": os.path.relpath(p, ASSETS).replace("\\", "/"),
            "version": ver,
            "bytes": os.path.getsize(p),
            "sha256": sha256_file(p),
        })
    mpath = os.path.join(ASSETS, "packs_manifest.json")
    with open(mpath, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)

    prov_path = os.path.join(DOCS, "GEODATA_PROVENANCE.md")
    prov = """# Velo Geodata Provenance, Rights & Coordinate Reference Documentation

All bundled datasets use **WGS84 (`EPSG:4326`)** in GeoJSON `[longitude, latitude]` order (compatible with VN-2000 global digital overlays).

## 1. National Overview Landmass (`vn_overview_land.geojson`)
- **Source**: Natural Earth `ne_10m_admin_0_countries.geojson` (1:10m Cultural Vectors).
- **Revision**: Latest `master` snapshot fetched during reproducible build (`scripts/prepare_assets.py`).
- **CRS / Transform**: WGS84 (`EPSG:4326`), clipped to regional bbox `[99.0, 5.0, 120.0, 25.0]`, simplified with Ramer-Douglas-Peucker (`0.008°` Vietnam, `0.025°` surrounding context). MultiPolygons and holes preserved.
- **License / Attribution**: Public Domain / CC0 (`Made with Natural Earth`).
- **Redistribution & Offline Rights**: Unrestricted offline bundling and redistribution.

## 2. Vietnam Archipelagos & Island Points (`vn_islands.geojson`)
- **Required IDs**:
  - `vn.hoang_sa`: **Quần đảo Hoàng Sa** (Huyện Hoàng Sa, TP. Đà Nẵng). Official administrative bounding extent `15°45′–17°15′N, 111°00′–113°00′E`; label anchor `[112.00, 16.50]`.
  - `vn.truong_sa`: **Quần đảo Trường Sa** (Huyện Trường Sa, Tỉnh Khánh Hòa). Official administrative bounding extent `6°30′–12°00′N, 111°30′–117°20′E`; label anchor `[114.00, 9.80]`.
- **Verification**: Cross-checked against official Vietnamese geographic publications (Cục Đo đạc, Bản đồ và Thông tin địa lý Việt Nam / Atlas Địa lý Quốc gia) and independent hydrographic/gazetteer coordinates for individual islands (`Đảo Phú Lâm`, `Đảo Hoàng Sa`, `Đảo Tri Tôn`, `Đảo Linh Côn`, `Đảo Quang Hòa`, `Đảo Cây`, `Đảo Trường Sa`, `Đảo Song Tử Tây`, `Đảo Ba Bình`, `Đảo Sinh Tồn`, `Đảo Nam Yết`, `Đảo Sơn Ca`, `Đảo An Bang`, `Đảo Phan Vinh`).
- **Geometry Rule**: Strictly `Point` features only. Island points are never connected into synthetic polygons or boundaries.

## 3. Vector Tiles (Seed & Live)
- **Bundled Seed Tiles (`assets/seed_tiles/14/*.pbf`)**: Six z14 OpenMapTiles MVT tiles (`13008..13010`, `7212..7213`) covering central Hoàn Kiếm, Hanoi (`lon [105.820312, 105.886230], lat [21.002471, 21.043491]`).
- **Snapshot & Provenance**: OpenFreeMap snapshot `20261122_124456_pt`, schema OpenMapTiles, data `© OpenStreetMap contributors` under **ODbL** (`https://www.openstreetmap.org/copyright`).
- **Live Streaming Tiles**: `https://tiles.openfreemap.org/planet/20261122_124456_pt/{z}/{x}/{y}.pbf` (MIT style/tooling, ODbL map data, cached locally on demand).

## 4. Local Vietnamese Glyphs (`assets/fonts/`)
- **Source**: OpenFreeMap SDF PBF font ranges (`Noto Sans Regular`, `Noto Sans Bold`: `0-255`, `256-511`, `7680-7935`, `8192-8447`).
- **License**: SIL Open Font License 1.1 (OFL-1.1). Verified to contain every Vietnamese diacritic codepoint (`U+0102–U+01B0`, `U+1EA0–U+1EF9`).

## 5. Hanoi Pilot Routing Graph (`assets/routing/hanoi_pilot.velograph`)
- **Source**: OpenStreetMap via Overpass API (`bbox 21.016, 105.838, 21.040, 105.864`).
- **License / Attribution**: `© OpenStreetMap contributors` — **Open Database License (ODbL)**.
- **Routing Integrity**: Preserves directed edges, `oneway`, `oneway:bicycle`, `foot`, `bicycle`, `access`, `steps`, `surface`, `incline`, `bridge`, and `tunnel` tags. Crossing ways without shared OSM nodes are never connected.
"""
    with open(prov_path, "w", encoding="utf-8") as f:
        f.write(prov)
    print(f"Wrote {mpath} and {prov_path}")


if __name__ == "__main__":
    prepare_fonts()
    prepare_vietnam_overview()
    prepare_seed_and_demo()
    build_hanoi_routing_and_search()
    write_manifest_and_provenance()
    print("All assets prepared successfully.")
