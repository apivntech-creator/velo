use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;

use crate::geo::haversine_m;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailTier {
    Low,
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tile3dOutput {
    pub shadows_geojson: String,
    pub roofs_geojson: String,
    pub facades_geojson: String,
    pub foliage_geojson: String,
    pub building_count: usize,
}

#[derive(Debug, Clone)]
enum MvtValue {
    Str(String),
    Float(f64),
    Int(i64),
    Bool(bool),
}

#[derive(Debug, Clone)]
struct MvtFeature {
    geom_type: u32,
    tags: Vec<(String, MvtValue)>,
    rings: Vec<Vec<(i32, i32)>>,
}

#[derive(Debug, Clone)]
struct MvtLayer {
    name: String,
    extent: u32,
    features: Vec<MvtFeature>,
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut res = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        res |= ((b & 0x7f) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(res);
        }
        shift += 7;
    }
    None
}

fn zigzag(n: u32) -> i32 {
    ((n >> 1) as i32) ^ (-((n & 1) as i32))
}

fn skip_field(buf: &[u8], pos: &mut usize, wire_type: u64) -> Option<()> {
    match wire_type {
        0 => {
            read_varint(buf, pos)?;
        }
        1 => {
            if *pos + 8 > buf.len() {
                return None;
            }
            *pos += 8;
        }
        2 => {
            let len = read_varint(buf, pos)? as usize;
            if *pos + len > buf.len() {
                return None;
            }
            *pos += len;
        }
        5 => {
            if *pos + 4 > buf.len() {
                return None;
            }
            *pos += 4;
        }
        _ => return None,
    }
    Some(())
}

fn decode_value(buf: &[u8]) -> MvtValue {
    let mut pos = 0;
    let mut out = MvtValue::Bool(false);
    while pos < buf.len() {
        let Some(tag) = read_varint(buf, &mut pos) else {
            break;
        };
        let fn_num = tag >> 3;
        let wt = tag & 7;
        match (fn_num, wt) {
            (1, 2) => {
                if let Some(len) = read_varint(buf, &mut pos) {
                    let end = (pos + len as usize).min(buf.len());
                    out = MvtValue::Str(String::from_utf8_lossy(&buf[pos..end]).into_owned());
                    pos = end;
                }
            }
            (2, 5) => {
                if pos + 4 <= buf.len() {
                    let v = f32::from_le_bytes(buf[pos..pos + 4].try_into().unwrap());
                    out = MvtValue::Float(v as f64);
                    pos += 4;
                } else {
                    break;
                }
            }
            (3, 1) => {
                if pos + 8 <= buf.len() {
                    let v = f64::from_le_bytes(buf[pos..pos + 8].try_into().unwrap());
                    out = MvtValue::Float(v);
                    pos += 8;
                } else {
                    break;
                }
            }
            (4, 0) => {
                if let Some(v) = read_varint(buf, &mut pos) {
                    out = MvtValue::Int(v as i64);
                }
            }
            (5, 0) => {
                if let Some(v) = read_varint(buf, &mut pos) {
                    out = MvtValue::Int(v as i64);
                }
            }
            (6, 0) => {
                if let Some(v) = read_varint(buf, &mut pos) {
                    let sv = ((v >> 1) as i64) ^ (-((v & 1) as i64));
                    out = MvtValue::Int(sv);
                }
            }
            (7, 0) => {
                if let Some(v) = read_varint(buf, &mut pos) {
                    out = MvtValue::Bool(v != 0);
                }
            }
            _ => {
                if skip_field(buf, &mut pos, wt).is_none() {
                    break;
                }
            }
        }
    }
    out
}

fn decode_geometry_rings(cmds: &[u32]) -> Vec<Vec<(i32, i32)>> {
    let mut rings = Vec::new();
    let mut cur_ring = Vec::new();
    let mut cx = 0i32;
    let mut cy = 0i32;
    let mut i = 0usize;
    while i < cmds.len() {
        let cmd_int = cmds[i];
        i += 1;
        let cmd = cmd_int & 0x7;
        let count = (cmd_int >> 3) as usize;
        match cmd {
            1 => {
                // MoveTo
                for _ in 0..count {
                    if i + 1 >= cmds.len() {
                        break;
                    }
                    cx += zigzag(cmds[i]);
                    cy += zigzag(cmds[i + 1]);
                    i += 2;
                    if !cur_ring.is_empty() {
                        rings.push(std::mem::take(&mut cur_ring));
                    }
                    cur_ring.push((cx, cy));
                }
            }
            2 => {
                // LineTo
                for _ in 0..count {
                    if i + 1 >= cmds.len() {
                        break;
                    }
                    cx += zigzag(cmds[i]);
                    cy += zigzag(cmds[i + 1]);
                    i += 2;
                    cur_ring.push((cx, cy));
                }
            }
            7 => {
                // ClosePath
                if let Some(&first) = cur_ring.first() {
                    if cur_ring.last() != Some(&first) {
                        cur_ring.push(first);
                    }
                }
                if !cur_ring.is_empty() {
                    rings.push(std::mem::take(&mut cur_ring));
                }
            }
            _ => break,
        }
    }
    if !cur_ring.is_empty() {
        rings.push(cur_ring);
    }
    rings
}

fn decode_mvt_layers(raw: &[u8], wanted: &[&str]) -> Vec<MvtLayer> {
    let mut layers = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(tag) = read_varint(raw, &mut pos) else {
            break;
        };
        let fn_num = tag >> 3;
        let wt = tag & 7;
        if fn_num == 3 && wt == 2 {
            let Some(len) = read_varint(raw, &mut pos) else {
                break;
            };
            let end = (pos + len as usize).min(raw.len());
            if let Some(layer) = decode_single_layer(&raw[pos..end], wanted) {
                layers.push(layer);
            }
            pos = end;
        } else if skip_field(raw, &mut pos, wt).is_none() {
            break;
        }
    }
    layers
}

fn decode_single_layer(buf: &[u8], wanted: &[&str]) -> Option<MvtLayer> {
    let mut pos = 0usize;
    let mut name = String::new();
    let mut extent = 4096u32;
    let mut keys: Vec<String> = Vec::new();
    let mut vals: Vec<MvtValue> = Vec::new();
    let mut raw_feats: Vec<&[u8]> = Vec::new();

    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos)?;
        let fn_num = tag >> 3;
        let wt = tag & 7;
        match (fn_num, wt) {
            (1, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = (pos + len).min(buf.len());
                name = String::from_utf8_lossy(&buf[pos..end]).into_owned();
                pos = end;
            }
            (2, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = (pos + len).min(buf.len());
                raw_feats.push(&buf[pos..end]);
                pos = end;
            }
            (3, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = (pos + len).min(buf.len());
                keys.push(String::from_utf8_lossy(&buf[pos..end]).into_owned());
                pos = end;
            }
            (4, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = (pos + len).min(buf.len());
                vals.push(decode_value(&buf[pos..end]));
                pos = end;
            }
            (5, 0) => {
                extent = read_varint(buf, &mut pos)? as u32;
            }
            _ => {
                skip_field(buf, &mut pos, wt)?;
            }
        }
    }

    if !wanted.contains(&name.as_str()) {
        return None;
    }

    let mut features = Vec::with_capacity(raw_feats.len());
    for fbuf in raw_feats {
        if let Some(feat) = decode_feature(fbuf, &keys, &vals) {
            features.push(feat);
        }
    }

    Some(MvtLayer {
        name,
        extent: extent.max(1),
        features,
    })
}

fn decode_feature(buf: &[u8], keys: &[String], vals: &[MvtValue]) -> Option<MvtFeature> {
    let mut pos = 0usize;
    let mut tag_idxs = Vec::new();
    let mut geom_type = 0u32;
    let mut geom_cmds = Vec::new();

    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos)?;
        let fn_num = tag >> 3;
        let wt = tag & 7;
        match (fn_num, wt) {
            (2, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = (pos + len).min(buf.len());
                let mut p = pos;
                while p < end {
                    tag_idxs.push(read_varint(buf, &mut p)? as usize);
                }
                pos = end;
            }
            (3, 0) => {
                geom_type = read_varint(buf, &mut pos)? as u32;
            }
            (4, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = (pos + len).min(buf.len());
                let mut p = pos;
                while p < end {
                    geom_cmds.push(read_varint(buf, &mut p)? as u32);
                }
                pos = end;
            }
            _ => {
                skip_field(buf, &mut pos, wt)?;
            }
        }
    }

    let mut tags = Vec::new();
    for pair in tag_idxs.chunks_exact(2) {
        if let (Some(k), Some(v)) = (keys.get(pair[0]), vals.get(pair[1])) {
            tags.push((k.clone(), v.clone()));
        }
    }
    let rings = decode_geometry_rings(&geom_cmds);
    Some(MvtFeature {
        geom_type,
        tags,
        rings,
    })
}

fn tile_xy_to_lonlat(z: u32, x: u32, y: u32, extent: f64, px: f64, py: f64) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let tx = x as f64 + px / extent;
    let ty = y as f64 + py / extent;
    let lon = tx / n * 360.0 - 180.0;
    let lat = (PI * (1.0 - 2.0 * ty / n)).sinh().atan().to_degrees();
    (lon, lat)
}

/// Signed shoelace area in tile coordinates (y-down): positive = exterior ring (CW in MVT), negative = hole.
fn signed_area_tile(ring: &[(i32, i32)]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for w in ring.windows(2) {
        sum += (w[0].0 as f64) * (w[1].1 as f64) - (w[1].0 as f64) * (w[0].1 as f64);
    }
    0.5 * sum
}

/// Group MVT Polygon rings into GeoJSON MultiPolygon structures preserving exterior + holes!
pub fn group_mvt_polygons(rings: &[Vec<(i32, i32)>]) -> Vec<Vec<Vec<(f64, f64)>>> {
    let mut polys: Vec<Vec<Vec<(f64, f64)>>> = Vec::new();
    for ring in rings {
        if ring.len() < 4 {
            continue;
        }
        let area = signed_area_tile(ring);
        if area.abs() < 1.0 {
            continue;
        }
        let f_ring: Vec<(f64, f64)> = ring.iter().map(|&(x, y)| (x as f64, y as f64)).collect();
        if area > 0.0 {
            polys.push(vec![f_ring]);
        } else if let Some(last_poly) = polys.last_mut() {
            last_poly.push(f_ring);
        }
    }
    polys
}

fn ring_centroid(ring: &[(f64, f64)]) -> (f64, f64) {
    let n = ring.len().saturating_sub(1).max(1);
    let mut sx = 0.0;
    let mut sy = 0.0;
    for &(x, y) in ring.iter().take(n) {
        sx += x;
        sy += y;
    }
    (sx / n as f64, sy / n as f64)
}

fn scale_ring_about_centroid(ring: &[(f64, f64)], cx: f64, cy: f64, scale: f64) -> Vec<(f64, f64)> {
    ring.iter()
        .map(|&(x, y)| (cx + (x - cx) * scale, cy + (y - cy) * scale))
        .collect()
}

fn deterministic_hash(z: u32, x: u32, y: u32, cx: f64, cy: f64) -> u64 {
    let ix = (cx.round() as i64).wrapping_mul(73856093);
    let iy = (cy.round() as i64).wrapping_mul(19349663);
    let iz = (z as i64 * 83492791) ^ (x as i64 * 2971215073) ^ (y as i64 * 49979687);
    (ix ^ iy ^ iz) as u64
}

fn empty_fc() -> String {
    r#"{"type":"FeatureCollection","features":[]}"#.to_string()
}

/// Processes a single MVT tile locally in Rust into deterministic 3D architectural batches.
/// `tile_z` is the MVT tile zoom (typically 14) used for tile coordinate projection;
/// `view_zoom` is the camera zoom controlling the detail budget:
/// - view_zoom < 14.0: empty
/// - 14.0 <= view_zoom < 16.0: base MVT buildings only (empty extra overlays)
/// - 16.0 <= view_zoom < 17.4: roofs + soft shadows + park/greenway foliage (if Full)
/// - view_zoom >= 17.4: also nearby facade/window details (if Full)
pub fn process_tile_3d(
    tile_bytes: &[u8],
    tile_z: u32,
    x: u32,
    y: u32,
    view_zoom: f64,
    is_night: bool,
    detail: DetailTier,
    turn_pos: Option<(f64, f64)>,
) -> Tile3dOutput {
    if view_zoom < 16.0 || detail == DetailTier::Low {
        return Tile3dOutput {
            shadows_geojson: empty_fc(),
            roofs_geojson: empty_fc(),
            facades_geojson: empty_fc(),
            foliage_geojson: empty_fc(),
            building_count: 0,
        };
    }

    let layers = decode_mvt_layers(tile_bytes, &["building", "landcover", "park"]);
    let mut shadow_feats = Vec::new();
    let mut roof_feats = Vec::new();
    let mut facade_feats = Vec::new();
    let mut foliage_feats = Vec::new();
    let mut building_count = 0usize;

    let to_ll_ring = |extent: f64, ring: &[(f64, f64)]| -> Vec<[f64; 2]> {
        ring.iter()
            .map(|&(px, py)| {
                let (lon, lat) = tile_xy_to_lonlat(tile_z, x, y, extent, px, py);
                [
                    (lon * 1_000_000.0).round() / 1_000_000.0,
                    (lat * 1_000_000.0).round() / 1_000_000.0,
                ]
            })
            .collect()
    };

    for layer in &layers {
        let ext = layer.extent as f64;
        if layer.name == "building" {
            for feat in &layer.features {
                if feat.geom_type != 3 {
                    continue;
                }
                let mut map_tags: HashMap<&str, &MvtValue> = HashMap::new();
                for (k, v) in &feat.tags {
                    map_tags.insert(k.as_str(), v);
                }
                if matches!(map_tags.get("hide_3d"), Some(MvtValue::Bool(true))) {
                    continue;
                }
                let raw_h = match map_tags.get("render_height") {
                    Some(MvtValue::Float(v)) => *v,
                    Some(MvtValue::Int(v)) => *v as f64,
                    _ => -1.0,
                };
                let raw_base = match map_tags.get("render_min_height") {
                    Some(MvtValue::Float(v)) => (*v).max(0.0),
                    Some(MvtValue::Int(v)) => (*v as f64).max(0.0),
                    _ => 0.0,
                };

                let polys = group_mvt_polygons(&feat.rings);
                for poly in polys {
                    building_count += 1;
                    let ext_ring = &poly[0];
                    let (cx, cy) = ring_centroid(ext_ring);
                    let seed = deterministic_hash(tile_z, x, y, cx, cy);
                    let height = if raw_h > 0.5 {
                        raw_h.clamp(3.0, 260.0)
                    } else {
                        7.0 + ((seed % 5) as f64) * 3.0
                    };
                    let base = raw_base.min(height - 2.0).max(0.0);

                    let (c_lon, c_lat) = tile_xy_to_lonlat(tile_z, x, y, ext, cx, cy);
                    let near_turn = turn_pos
                        .map(|(tl, tln)| haversine_m(c_lat, c_lon, tl, tln) < 28.0)
                        .unwrap_or(false);

                    // 1. Soft directional shadow (Day mode, ground-level, offset SE from NW sun)
                    if !is_night && !near_turn && view_zoom >= 16.0 {
                        let shift = (height * 0.45).clamp(2.5, 22.0);
                        let shadow_ring: Vec<(f64, f64)> = ext_ring
                            .iter()
                            .map(|&(px, py)| (px + shift, py + shift * 0.75))
                            .collect();
                        let coords: Vec<Vec<[f64; 2]>> = std::iter::once(to_ll_ring(ext, &shadow_ring))
                            .chain(poly[1..].iter().map(|h| {
                                let sh: Vec<(f64, f64)> =
                                    h.iter().map(|&(px, py)| (px + shift, py + shift * 0.75)).collect();
                                to_ll_ring(ext, &sh)
                            }))
                            .collect();
                        shadow_feats.push(serde_json::json!({
                            "type": "Feature",
                            "properties": {},
                            "geometry": {"type": "Polygon", "coordinates": coords}
                        }));
                    }

                    // 2. Differentiated stepped architectural roof (view_zoom >= 16.0), preserving holes
                    if view_zoom >= 16.0 && !near_turn && height >= 6.0 {
                        let inset = if (seed % 3) == 0 { 0.82 } else { 0.74 };
                        let roof_ext = scale_ring_about_centroid(ext_ring, cx, cy, inset);
                        let mut coords = vec![to_ll_ring(ext, &roof_ext)];
                        for hole in &poly[1..] {
                            coords.push(to_ll_ring(ext, &scale_ring_about_centroid(hole, cx, cy, inset)));
                        }
                        let roof_cap_h = height + (1.2 + ((seed >> 4) % 3) as f64 * 0.8);
                        let roof_tone = if is_night {
                            match seed % 3 {
                                0 => "#1B334D",
                                1 => "#203B58",
                                _ => "#172E46",
                            }
                        } else {
                            match seed % 4 {
                                0 => "#B55D4C", // warm terracotta tile crown
                                1 => "#D6CFC4", // light stone parapet
                                2 => "#6C838B", // slate roof
                                _ => "#C9B99F", // Hanoi colonial ochre
                            }
                        };
                        roof_feats.push(serde_json::json!({
                            "type": "Feature",
                            "properties": {
                                "h": roof_cap_h,
                                "b": height,
                                "c": roof_tone
                            },
                            "geometry": {"type": "Polygon", "coordinates": coords}
                        }));
                    }

                    // 3. Restrained facade / warm window accents on taller buildings (view_zoom >= 17.4)
                    if view_zoom >= 17.4 && !near_turn && height >= 10.0 && height - base >= 7.0 && ext_ring.len() >= 5 {
                        let lit = (seed % 3) == 0; // restrained ~33% of buildings
                        if !is_night || lit {
                            let win_scale = 1.012;
                            let band_ext = scale_ring_about_centroid(ext_ring, cx, cy, win_scale);
                            let mut coords = vec![to_ll_ring(ext, &band_ext)];
                            for hole in &poly[1..] {
                                coords.push(to_ll_ring(ext, hole));
                            }
                            let win_b = (base + (height - base) * 0.48).min(height - 2.2);
                            let win_h = (win_b + 1.5).min(height - 0.7);
                            if win_h > win_b {
                                facade_feats.push(serde_json::json!({
                                    "type": "Feature",
                                    "properties": {
                                        "h": win_h,
                                        "b": win_b,
                                        "c": if is_night { "#FFD591" } else { "#8AB2BA" }
                                    },
                                    "geometry": {"type": "Polygon", "coordinates": coords}
                                }));
                            }
                        }
                    }
                }
            }
        } else if (layer.name == "park" || layer.name == "landcover") && view_zoom >= 16.0 {
            for feat in &layer.features {
                if feat.geom_type != 3 {
                    continue;
                }
                let is_green = feat.tags.iter().any(|(k, v)| {
                    (k == "class" || k == "subclass")
                        && matches!(
                            v,
                            MvtValue::Str(s)
                                if matches!(
                                    s.as_str(),
                                    "grass" | "wood" | "forest" | "park" | "garden" | "recreation_ground"
                                )
                        )
                }) || layer.name == "park";
                if !is_green {
                    continue;
                }
                let polys = group_mvt_polygons(&feat.rings);
                for poly in polys {
                    let (cx, cy) = ring_centroid(&poly[0]);
                    let (lon, lat) = tile_xy_to_lonlat(tile_z, x, y, ext, cx, cy);
                    if turn_pos
                        .map(|(tl, tln)| haversine_m(lat, lon, tl, tln) < 22.0)
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let seed = deterministic_hash(tile_z, x, y, cx, cy);
                    let r = 2.6 + (seed % 3) as f64 * 0.65; // realistic ~4-6m tree canopy
                    let pts: Vec<[f64; 2]> = (0..=10)
                        .map(|i| {
                            let ang = (i as f64 / 10.0) * 2.0 * PI;
                            let (plon, plat) = tile_xy_to_lonlat(
                                tile_z,
                                x,
                                y,
                                ext,
                                cx + r * ang.cos(),
                                cy + r * ang.sin(),
                            );
                            [
                                (plon * 1_000_000.0).round() / 1_000_000.0,
                                (plat * 1_000_000.0).round() / 1_000_000.0,
                            ]
                        })
                        .collect();
                    foliage_feats.push(serde_json::json!({
                        "type": "Feature",
                        "properties": {
                            "h": 4.2 + (seed % 3) as f64 * 0.8,
                            "b": 1.4,
                            "c": if is_night { "#194345" } else { "#55A668" }
                        },
                        "geometry": {"type": "Polygon", "coordinates": [pts]}
                    }));
                }
            }
        }
    }

    let make_fc = |feats: Vec<serde_json::Value>| -> String {
        serde_json::json!({
            "type": "FeatureCollection",
            "features": feats
        })
        .to_string()
    };

    Tile3dOutput {
        shadows_geojson: make_fc(shadow_feats),
        roofs_geojson: make_fc(roof_feats),
        facades_geojson: make_fc(facade_feats),
        foliage_geojson: make_fc(foliage_feats),
        building_count,
    }
}
