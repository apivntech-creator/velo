# Velo Geodata Provenance, Rights & Coordinate Reference Documentation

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
