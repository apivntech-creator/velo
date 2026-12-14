use std::f64::consts::PI;

pub const EARTH_RADIUS_M: f64 = 6_371_000.0;

/// Normalize longitude difference into [-180, 180] for antimeridian safety.
#[inline]
pub fn normalize_delta_lon(lon1: f64, lon2: f64) -> f64 {
    let mut dl = (lon2 - lon1) % 360.0;
    if dl > 180.0 {
        dl -= 360.0;
    } else if dl < -180.0 {
        dl += 360.0;
    }
    dl
}

/// Normalize any longitude into [-180, 180].
#[inline]
pub fn normalize_lon(lon: f64) -> f64 {
    let mut l = (lon + 180.0).rem_euclid(360.0) - 180.0;
    if l == -180.0 && lon > 0.0 {
        l = 180.0;
    }
    l
}

/// Great-circle Haversine distance in meters (antimeridian-safe).
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let p1 = lat1.to_radians();
    let p2 = lat2.to_radians();
    let dp = (lat2 - lat1).to_radians();
    let dl = normalize_delta_lon(lon1, lon2).to_radians();
    let sin_dp = (dp * 0.5).sin();
    let sin_dl = (dl * 0.5).sin();
    let a = sin_dp * sin_dp + p1.cos() * p2.cos() * sin_dl * sin_dl;
    let c = 2.0 * a.clamp(0.0, 1.0).sqrt().asin();
    EARTH_RADIUS_M * c
}

/// Initial compass bearing from (lat1, lon1) to (lat2, lon2) in degrees [0, 360).
pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let p1 = lat1.to_radians();
    let p2 = lat2.to_radians();
    let dl = normalize_delta_lon(lon1, lon2).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// Shortest signed angular difference from `from_deg` to `to_deg` in (-180, 180].
#[inline]
pub fn shortest_angle_delta(from_deg: f64, to_deg: f64) -> f64 {
    let mut d = (to_deg - from_deg) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d <= -180.0 {
        d += 360.0;
    }
    d
}

/// Project point P onto segment AB using local equirectangular coordinates (accurate for short street segments).
/// Returns `(distance_m, fraction_along_0_to_1, proj_lat, proj_lon)`.
pub fn point_to_segment_m(
    p_lat: f64,
    p_lon: f64,
    a_lat: f64,
    a_lon: f64,
    b_lat: f64,
    b_lon: f64,
) -> (f64, f64, f64, f64) {
    let mid_lat_rad = ((a_lat + b_lat) * 0.5).to_radians();
    let cos_lat = mid_lat_rad.cos().max(1e-6);
    let m_per_deg_lat = 111_195.0;
    let m_per_deg_lon = 111_195.0 * cos_lat;

    let ax = 0.0_f64;
    let ay = 0.0_f64;
    let bx = normalize_delta_lon(a_lon, b_lon) * m_per_deg_lon;
    let by = (b_lat - a_lat) * m_per_deg_lat;
    let px = normalize_delta_lon(a_lon, p_lon) * m_per_deg_lon;
    let py = (p_lat - a_lat) * m_per_deg_lat;

    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq < 1e-9 {
        0.0
    } else {
        ((px * dx + py * dy) / len_sq).clamp(0.0, 1.0)
    };
    let proj_lat = a_lat + t * (b_lat - a_lat);
    let proj_lon = normalize_lon(a_lon + t * normalize_delta_lon(a_lon, b_lon));
    let dist = haversine_m(p_lat, p_lon, proj_lat, proj_lon);
    (dist, t, proj_lat, proj_lon)
}

/// Legacy RC4 baseline filter kept from `Neon/seed/core.rs` for regression checks.
pub fn legacy_segment(
    lat: f64,
    lon: f64,
    next_lat: f64,
    next_lon: f64,
    secs: f64,
    accuracy: f64,
    bike: i32,
) -> f64 {
    if !(accuracy >= 0.0 && accuracy <= 35.0 && secs > 0.0) {
        return -1.0;
    }
    let y = next_lat - lat;
    let x = ((next_lon - lon + 540.0) % 360.0 - 180.0)
        * ((lat + next_lat) * 0.5).to_radians().cos();
    let meters = (x * x + y * y).sqrt() * 111_195.0;
    if secs > 90.0 || meters > secs * (if bike == 1 { 22.0 } else { 4.5 }) + accuracy {
        return -2.0;
    }
    if meters < (accuracy * 0.6).max(3.0) {
        return 0.0;
    }
    meters
}

/// Web Mercator normalized [0..1, 0..1] projection for WGS84 coordinates.
pub fn wgs84_to_mercator01(lat: f64, lon: f64) -> (f64, f64) {
    let x = (lon + 180.0) / 360.0;
    let clamped_lat = lat.clamp(-85.05112878, 85.05112878);
    let sin_lat = clamped_lat.to_radians().sin();
    let y = 0.5 - ((1.0 + sin_lat) / (1.0 - sin_lat)).ln() / (4.0 * PI);
    (x, y)
}
