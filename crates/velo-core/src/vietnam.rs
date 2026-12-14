use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::camera::{compute_vietnam_overview_camera, project_wgs84_to_dp, SafeInsetsDp};
use crate::geo::haversine_m;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IslandFeature {
    pub id: String,
    pub kind: String,
    pub name_vi: String,
    pub label_lines: Option<String>,
    pub group_id: Option<String>,
    pub bounds: Option<[f64; 4]>,
    pub zoom_target: Option<f64>,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchPlace {
    pub id: String,
    pub name: String,
    pub kind: String, // "archipelago", "island", "city", "landmark", "street", "poi"
    pub lat: f64,
    pub lon: f64,
    pub subtitle: String,
    pub zoom_target: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VnValidationReport {
    pub ok: bool,
    pub errors: Vec<String>,
}

/// Complete Vietnamese Unicode diacritic folding for accented & unaccented search.
pub fn vietnamese_fold(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            'đ' | 'Đ' => 'd',
            'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ'
            | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ'
            | 'Ẵ' | 'Ặ' | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' | 'É' | 'È'
            | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ'
            | 'ờ' | 'ở' | 'ỡ' | 'ợ' | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ'
            | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'Ú' | 'Ù'
            | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
                continue;
            }
        };
        out.push(mapped);
    }
    out
}

pub fn parse_islands_geojson(geojson_str: &str) -> Result<Vec<IslandFeature>, String> {
    let val: serde_json::Value =
        serde_json::from_str(geojson_str).map_err(|e| format!("Invalid JSON: {e}"))?;
    let feats = val
        .get("features")
        .and_then(|f| f.as_array())
        .ok_or_else(|| "Missing features array".to_string())?;
    let mut out = Vec::with_capacity(feats.len());
    for feat in feats {
        let geom = feat
            .get("geometry")
            .ok_or_else(|| "Missing geometry".to_string())?;
        let gtype = geom.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if gtype != "Point" {
            return Err(format!(
                "Forbidden island geometry type '{gtype}': only Point features allowed"
            ));
        }
        let coords = geom
            .get("coordinates")
            .and_then(|c| c.as_array())
            .ok_or_else(|| "Missing Point coordinates".to_string())?;
        if coords.len() < 2 {
            return Err("Point coordinates length < 2".to_string());
        }
        let lon = coords[0].as_f64().ok_or("Invalid lon")?;
        let lat = coords[1].as_f64().ok_or("Invalid lat")?;
        let props = feat
            .get("properties")
            .ok_or_else(|| "Missing properties".to_string())?;
        let id = props
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kind = props
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let name_vi = props
            .get("name_vi")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let label_lines = props
            .get("label_lines")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let group_id = props
            .get("group_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let zoom_target = props.get("zoom_target").and_then(|v| v.as_f64());
        let bounds = props.get("bounds").and_then(|b| b.as_array()).and_then(|a| {
            if a.len() == 4 {
                Some([
                    a[0].as_f64()?,
                    a[1].as_f64()?,
                    a[2].as_f64()?,
                    a[3].as_f64()?,
                ])
            } else {
                None
            }
        });
        out.push(IslandFeature {
            id,
            kind,
            name_vi,
            label_lines,
            group_id,
            bounds,
            zoom_target,
            lat,
            lon,
        });
    }
    Ok(out)
}

/// Validates Vietnam archipelago features against independent official bounds and screens.
pub fn validate_vietnam_dataset(
    islands_geojson: &str,
    available_glyphs: Option<&HashSet<u32>>,
) -> VnValidationReport {
    let mut errors = Vec::new();
    let feats = match parse_islands_geojson(islands_geojson) {
        Ok(f) => f,
        Err(e) => {
            return VnValidationReport {
                ok: false,
                errors: vec![e],
            }
        }
    };

    let hs: Vec<&IslandFeature> = feats.iter().filter(|f| f.id == "vn.hoang_sa").collect();
    let ts: Vec<&IslandFeature> = feats.iter().filter(|f| f.id == "vn.truong_sa").collect();

    if hs.len() != 1 {
        errors.push(format!("Expected exactly 1 vn.hoang_sa feature, found {}", hs.len()));
    }
    if ts.len() != 1 {
        errors.push(format!("Expected exactly 1 vn.truong_sa feature, found {}", ts.len()));
    }

    if let Some(f) = hs.first() {
        if f.name_vi != "Quần đảo Hoàng Sa" {
            errors.push(format!("vn.hoang_sa wrong name_vi: {}", f.name_vi));
        }
        // Independent geographic reference: 15.75..17.25 N, 111.00..113.00 E
        if !(15.75..=17.25).contains(&f.lat) || !(111.00..=113.00).contains(&f.lon) {
            errors.push(format!(
                "vn.hoang_sa out of geographic reference bounds: ({}, {})",
                f.lat, f.lon
            ));
        }
    }
    if let Some(f) = ts.first() {
        if f.name_vi != "Quần đảo Trường Sa" {
            errors.push(format!("vn.truong_sa wrong name_vi: {}", f.name_vi));
        }
        // Independent geographic reference: 6.50..12.00 N, 111.50..117.34 E
        if !(6.50..=12.00).contains(&f.lat) || !(111.50..=117.34).contains(&f.lon) {
            errors.push(format!(
                "vn.truong_sa out of geographic reference bounds: ({}, {})",
                f.lat, f.lon
            ));
        }
    }

    // Check screens 360x800 and 412x915 dp for both visibility and non-occlusion
    if let (Some(hf), Some(tf)) = (hs.first(), ts.first()) {
        let screens = [(360.0, 800.0), (412.0, 915.0)];
        let insets = SafeInsetsDp {
            top: 120.0,
            bottom: 185.0,
            left: 16.0,
            right: 68.0,
        };
        for (w, h) in screens {
            let pose = compute_vietnam_overview_camera(w, h, &insets);
            let (hx, hy) = project_wgs84_to_dp(hf.lat, hf.lon, &pose, w, h);
            let (tx, ty) = project_wgs84_to_dp(tf.lat, tf.lon, &pose, w, h);

            let min_x = insets.left;
            let max_x = w - insets.right;
            let min_y = insets.top;
            let max_y = h - insets.bottom;

            if hx < min_x || hx > max_x || hy < min_y || hy > max_y {
                errors.push(format!(
                    "vn.hoang_sa occluded/offscreen at {w}x{h} dp: ({hx:.1}, {hy:.1}) vs safe [{min_x}..{max_x}, {min_y}..{max_y}]"
                ));
            }
            if tx < min_x || tx > max_x || ty < min_y || ty > max_y {
                errors.push(format!(
                    "vn.truong_sa occluded/offscreen at {w}x{h} dp: ({tx:.1}, {ty:.1}) vs safe [{min_x}..{max_x}, {min_y}..{max_y}]"
                ));
            }
            // Label boxes must not collide with each other
            if (hx - tx).abs() < 75.0 && (hy - ty).abs() < 40.0 {
                errors.push(format!(
                    "Archipelago labels overlap at {w}x{h} dp: HS=({hx:.1},{hy:.1}) TS=({tx:.1},{ty:.1})"
                ));
            }
        }
    }

    if let Some(glyphs) = available_glyphs {
        for required in ["Quần đảo Hoàng Sa", "Quần đảo Trường Sa"] {
            for ch in required.chars() {
                if !ch.is_whitespace() && !glyphs.contains(&(ch as u32)) {
                    errors.push(format!(
                        "Missing glyph U+{:04X} ('{ch}') for '{required}'",
                        ch as u32
                    ));
                }
            }
        }
    }

    VnValidationReport {
        ok: errors.is_empty(),
        errors,
    }
}

/// Builds combined searchable index distinguishing archipelagos from streets/cities.
pub fn build_search_index(
    islands_geojson: &str,
    cities_geojson: &str,
    hanoi_search_json: &str,
) -> Vec<SearchPlace> {
    let mut places = Vec::new();
    if let Ok(islands) = parse_islands_geojson(islands_geojson) {
        for f in islands {
            if f.kind == "archipelago" {
                places.push(SearchPlace {
                    id: f.id.clone(),
                    name: f.name_vi.clone(),
                    kind: "archipelago".to_string(),
                    lat: f.lat,
                    lon: f.lon,
                    subtitle: if f.id == "vn.hoang_sa" {
                        "Quần đảo Việt Nam · TP. Đà Nẵng".to_string()
                    } else {
                        "Quần đảo Việt Nam · Tỉnh Khánh Hòa".to_string()
                    },
                    zoom_target: f.zoom_target.unwrap_or(7.0),
                });
            }
        }
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(cities_geojson) {
        if let Some(feats) = val.get("features").and_then(|v| v.as_array()) {
            for feat in feats {
                let coords = feat.get("geometry").and_then(|g| g.get("coordinates")).and_then(|c| c.as_array());
                let props = feat.get("properties");
                if let (Some(c), Some(p)) = (coords, props) {
                    if let (Some(lon), Some(lat), Some(name), Some(id)) = (
                        c.first().and_then(|v| v.as_f64()),
                        c.get(1).and_then(|v| v.as_f64()),
                        p.get("name_vi").and_then(|v| v.as_str()),
                        p.get("id").and_then(|v| v.as_str()),
                    ) {
                        places.push(SearchPlace {
                            id: id.to_string(),
                            name: name.to_string(),
                            kind: "city".to_string(),
                            lat,
                            lon,
                            subtitle: "Thành phố Việt Nam".to_string(),
                            zoom_target: p.get("zoom_target").and_then(|v| v.as_f64()).unwrap_or(13.5),
                        });
                    }
                }
            }
        }
    }
    if let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(hanoi_search_json) {
        for item in items {
            if let (Some(id), Some(name), Some(kind), Some(lat), Some(lon)) = (
                item.get("id").and_then(|v| v.as_str()),
                item.get("name").and_then(|v| v.as_str()),
                item.get("kind").and_then(|v| v.as_str()),
                item.get("lat").and_then(|v| v.as_f64()),
                item.get("lon").and_then(|v| v.as_f64()),
            ) {
                let subtitle = item
                    .get("subtitle")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Hà Nội")
                    .to_string();
                places.push(SearchPlace {
                    id: id.to_string(),
                    name: name.to_string(),
                    kind: kind.to_string(),
                    lat,
                    lon,
                    subtitle,
                    zoom_target: if kind == "street" { 16.8 } else { 17.2 },
                });
            }
        }
    }
    places
}

pub fn search_places(query: &str, index: &[SearchPlace], limit: usize) -> Vec<SearchPlace> {
    let q_raw = query.trim().to_lowercase();
    let q_fold = vietnamese_fold(query.trim());
    if q_fold.is_empty() {
        return index.iter().take(limit).cloned().collect();
    }
    let mut scored: Vec<(i32, &SearchPlace)> = Vec::new();
    for p in index {
        let n_raw = p.name.to_lowercase();
        let n_fold = vietnamese_fold(&p.name);
        let s_fold = vietnamese_fold(&p.subtitle);
        let mut score = 0i32;
        if n_raw == q_raw {
            score += 1000;
        } else if n_fold == q_fold {
            score += 900;
        } else if n_raw.starts_with(&q_raw) {
            score += 750;
        } else if n_fold.starts_with(&q_fold) {
            score += 650;
        } else if n_fold.contains(&q_fold) {
            score += 450;
        } else if s_fold.contains(&q_fold) {
            score += 200;
        } else {
            continue;
        }
        // Distinguish archipelagos from streets explicitly
        if p.kind == "archipelago" && !q_fold.contains("duong") && !q_fold.contains("pho") {
            score += 120;
        }
        if p.kind == "street" && (q_fold.contains("duong") || q_fold.contains("pho")) {
            score += 150;
        }
        scored.push((score, p));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    scored.into_iter().take(limit).map(|(_, p)| p.clone()).collect()
}

/// Prevents routing across open sea (e.g. mainland <-> offshore archipelagos or long sea jumps).
pub fn is_open_sea_route(
    start_lat: f64,
    start_lon: f64,
    end_lat: f64,
    end_lon: f64,
    islands: &[IslandFeature],
) -> bool {
    for isl in islands {
        // Check if destination or origin is inside offshore archipelago bounding zones
        if let Some([w, s, e, n]) = isl.bounds {
            if (start_lon >= w && start_lon <= e && start_lat >= s && start_lat <= n)
                || (end_lon >= w && end_lon <= e && end_lat >= s && end_lat <= n)
            {
                return true;
            }
        }
        if haversine_m(end_lat, end_lon, isl.lat, isl.lon) < 50_000.0
            || haversine_m(start_lat, start_lon, isl.lat, isl.lon) < 50_000.0
        {
            return true;
        }
    }
    // Also reject large East Sea / offshore longitudes east of mainland coast (lon > 109.6 at lat < 20.5)
    let offshore_pt = |lat: f64, lon: f64| -> bool { lon > 109.6 && lat < 20.8 };
    offshore_pt(start_lat, start_lon) || offshore_pt(end_lat, end_lon)
}
