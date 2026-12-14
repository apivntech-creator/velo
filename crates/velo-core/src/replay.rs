use serde::{Deserialize, Serialize};

use crate::geo::{bearing_deg, haversine_m};
use crate::tracking::TrackPoint;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayFrame {
    pub point_idx: usize,
    pub segment_idx: u32,
    pub lat: f64,
    pub lon: f64,
    pub bearing_deg: f64,
    pub elapsed_active_ms: i64,
    pub total_active_ms: i64,
    pub progress_0_to_1: f64,
    pub distance_m: f64,
    pub finished: bool,
}

/// Timestamp-based multi-segment replay engine.
/// Never interpolates a gap or segment boundary as traveled distance!
#[derive(Debug, Clone)]
pub struct ReplayEngine {
    points: Vec<TrackPoint>,
    /// Cumulative active time (ms) per point, excluding pauses/gaps between segments.
    active_times_ms: Vec<i64>,
    total_active_ms: i64,
}

impl ReplayEngine {
    pub fn new(points: Vec<TrackPoint>) -> Self {
        let mut active_times_ms = Vec::with_capacity(points.len());
        let mut acc_ms = 0i64;
        for (i, pt) in points.iter().enumerate() {
            if i > 0 {
                let prev = &points[i - 1];
                if pt.segment_idx == prev.segment_idx && pt.monotonic_ms > prev.monotonic_ms {
                    acc_ms += pt.monotonic_ms - prev.monotonic_ms;
                }
            }
            active_times_ms.push(acc_ms);
        }
        Self {
            points,
            active_times_ms,
            total_active_ms: acc_ms,
        }
    }

    pub fn total_active_ms(&self) -> i64 {
        self.total_active_ms
    }

    pub fn frame_at_active_ms(&self, target_ms: i64) -> Option<ReplayFrame> {
        if self.points.is_empty() {
            return None;
        }
        if self.points.len() == 1 || self.total_active_ms <= 0 {
            let p = &self.points[0];
            return Some(ReplayFrame {
                point_idx: 0,
                segment_idx: p.segment_idx,
                lat: p.lat,
                lon: p.lon,
                bearing_deg: p.bearing_deg.unwrap_or(0.0),
                elapsed_active_ms: 0,
                total_active_ms: self.total_active_ms,
                progress_0_to_1: 1.0,
                distance_m: p.cum_distance_m,
                finished: true,
            });
        }

        let clamped = target_ms.clamp(0, self.total_active_ms);
        let finished = target_ms >= self.total_active_ms;

        // O(log N) binary search over 10,000+ points
        let pos = self
            .active_times_ms
            .partition_point(|&t| t <= clamped)
            .saturating_sub(1);
        let idx = pos.min(self.points.len() - 1);
        let a = &self.points[idx];
        let ta = self.active_times_ms[idx];

        if idx + 1 >= self.points.len() {
            return Some(ReplayFrame {
                point_idx: idx,
                segment_idx: a.segment_idx,
                lat: a.lat,
                lon: a.lon,
                bearing_deg: a.bearing_deg.unwrap_or(0.0),
                elapsed_active_ms: self.total_active_ms,
                total_active_ms: self.total_active_ms,
                progress_0_to_1: 1.0,
                distance_m: a.cum_distance_m,
                finished: true,
            });
        }

        let b = &self.points[idx + 1];
        let tb = self.active_times_ms[idx + 1];

        // If crossing a segment gap, NEVER interpolate across the gap!
        if a.segment_idx != b.segment_idx || tb <= ta {
            return Some(ReplayFrame {
                point_idx: idx,
                segment_idx: a.segment_idx,
                lat: a.lat,
                lon: a.lon,
                bearing_deg: a.bearing_deg.unwrap_or(0.0),
                elapsed_active_ms: clamped,
                total_active_ms: self.total_active_ms,
                progress_0_to_1: clamped as f64 / self.total_active_ms as f64,
                distance_m: a.cum_distance_m,
                finished,
            });
        }

        let frac = ((clamped - ta) as f64 / (tb - ta) as f64).clamp(0.0, 1.0);
        let lat = a.lat + frac * (b.lat - a.lat);
        let lon = a.lon + frac * (b.lon - a.lon);
        let seg_d = haversine_m(a.lat, a.lon, b.lat, b.lon);
        let dist = a.cum_distance_m + frac * seg_d;
        let brg = if seg_d > 0.5 {
            bearing_deg(a.lat, a.lon, b.lat, b.lon)
        } else {
            a.bearing_deg.unwrap_or(0.0)
        };

        Some(ReplayFrame {
            point_idx: idx,
            segment_idx: a.segment_idx,
            lat,
            lon,
            bearing_deg: brg,
            elapsed_active_ms: clamped,
            total_active_ms: self.total_active_ms,
            progress_0_to_1: clamped as f64 / self.total_active_ms as f64,
            distance_m: dist,
            finished,
        })
    }
}
