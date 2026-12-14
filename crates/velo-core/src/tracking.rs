use serde::{Deserialize, Serialize};

use crate::geo::{bearing_deg, haversine_m};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackingState {
    Idle,
    Acquiring,
    Recording,
    Paused,
    SignalLost,
    Interrupted,
    Saving,
    Saved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TravelProfile {
    Walk,
    Bike,
}

impl TravelProfile {
    pub fn max_speed_mps(self) -> f64 {
        match self {
            TravelProfile::Walk => 4.5,
            TravelProfile::Bike => 22.0,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TravelProfile::Walk => "walk",
            TravelProfile::Bike => "bike",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GpsFix {
    pub monotonic_ms: i64,
    pub utc_ms: i64,
    pub lat: f64,
    pub lon: f64,
    pub accuracy_m: f64,
    pub speed_mps: Option<f64>,
    pub bearing_deg: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackPoint {
    pub trip_id: String,
    pub seq: u64,
    pub segment_idx: u32,
    pub monotonic_ms: i64,
    pub utc_ms: i64,
    pub lat: f64,
    pub lon: f64,
    pub accuracy_m: f64,
    pub speed_mps: Option<f64>,
    pub bearing_deg: Option<f64>,
    pub cum_distance_m: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackingConfig {
    pub max_accuracy_m: f64,
    pub max_gap_ms: i64,
    pub signal_lost_ms: i64,
    pub min_valid_distance_m: f64,
}

impl Default for TrackingConfig {
    fn default() -> Self {
        Self {
            max_accuracy_m: 35.0,
            max_gap_ms: 90_000,
            signal_lost_ms: 30_000,
            min_valid_distance_m: 5.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryAction {
    ResumeNewSegment,
    SavePartial,
    Discard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub session_id: String,
    pub cmd_seq: u64,
    pub state: TrackingState,
    pub profile: TravelProfile,
    pub distance_m: f64,
    pub active_ms: i64,
    pub segment_count: u32,
    pub point_count: u64,
    pub avg_speed_kmh: Option<f64>,
    pub walk_pace_min_per_km: Option<f64>,
    pub last_lat: Option<f64>,
    pub last_lon: Option<f64>,
    pub last_accuracy_m: Option<f64>,
    pub last_bearing_deg: Option<f64>,
    pub last_speed_mps: Option<f64>,
    #[serde(default)]
    pub last_fix_ms: Option<i64>,
    pub has_reliable_fix: bool,
    pub started_utc_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestResult {
    pub snapshot: SessionSnapshot,
    pub appended_points: Vec<TrackPoint>,
    pub rejected_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointData {
    pub session_id: String,
    pub profile: TravelProfile,
    pub state: TrackingState,
    pub distance_m: f64,
    pub active_ms: i64,
    pub current_segment: u32,
    pub segment_count: u32,
    pub next_point_seq: u64,
    pub started_utc_ms: Option<i64>,
    pub last_anchor: Option<GpsFix>,
}

#[derive(Debug, Clone)]
pub struct TrackingEngine {
    config: TrackingConfig,
    session_id: String,
    cmd_seq: u64,
    state: TrackingState,
    profile: TravelProfile,
    distance_m: f64,
    active_ms: i64,
    active_window_start_ms: Option<i64>,
    current_segment: u32,
    segment_count: u32,
    next_point_seq: u64,
    started_utc_ms: Option<i64>,
    last_anchor: Option<GpsFix>,
    last_fix_monotonic_ms: Option<i64>,
    open_new_segment_on_next_fix: bool,
    last_bearing_deg: Option<f64>,
    last_speed_mps: Option<f64>,
}

impl TrackingEngine {
    pub fn new(config: TrackingConfig) -> Self {
        Self {
            config,
            session_id: String::new(),
            cmd_seq: 0,
            state: TrackingState::Idle,
            profile: TravelProfile::Walk,
            distance_m: 0.0,
            active_ms: 0,
            active_window_start_ms: None,
            current_segment: 0,
            segment_count: 0,
            next_point_seq: 0,
            started_utc_ms: None,
            last_anchor: None,
            last_fix_monotonic_ms: None,
            open_new_segment_on_next_fix: false,
            last_bearing_deg: None,
            last_speed_mps: None,
        }
    }

    pub fn from_checkpoint(config: TrackingConfig, cp: CheckpointData) -> Self {
        let mut eng = Self::new(config);
        eng.session_id = cp.session_id;
        eng.profile = cp.profile;
        eng.state = TrackingState::Interrupted;
        eng.distance_m = cp.distance_m;
        eng.active_ms = cp.active_ms;
        eng.current_segment = cp.current_segment;
        eng.segment_count = cp.segment_count;
        eng.next_point_seq = cp.next_point_seq;
        eng.started_utc_ms = cp.started_utc_ms;
        eng.last_anchor = cp.last_anchor;
        eng.open_new_segment_on_next_fix = true;
        eng
    }

    pub fn to_checkpoint(&self) -> CheckpointData {
        CheckpointData {
            session_id: self.session_id.clone(),
            profile: self.profile,
            state: self.state,
            distance_m: self.distance_m,
            active_ms: self.active_ms,
            current_segment: self.current_segment,
            segment_count: self.segment_count,
            next_point_seq: self.next_point_seq,
            started_utc_ms: self.started_utc_ms,
            last_anchor: self.last_anchor,
        }
    }

    pub fn set_profile(&mut self, profile: TravelProfile) {
        // There is one activity type per checkpoint and exported GPX.
        // Do not relabel recorded or recovered points on a late UI command.
        if self.state == TrackingState::Idle { self.profile = profile; }
    }

    /// Idempotent Start command.
    pub fn start(&mut self, session_id: String, profile: TravelProfile, monotonic_ms: i64, utc_ms: i64) -> bool {
        self.cmd_seq += 1;
        match self.state {
            TrackingState::Idle | TrackingState::Saved => {
                self.session_id = session_id;
                self.profile = profile;
                self.state = TrackingState::Acquiring;
                self.distance_m = 0.0;
                self.active_ms = 0;
                self.active_window_start_ms = None;
                self.current_segment = 0;
                self.segment_count = 0;
                self.next_point_seq = 0;
                self.started_utc_ms = Some(utc_ms);
                self.last_anchor = None;
                self.last_fix_monotonic_ms = None;
                self.open_new_segment_on_next_fix = false;
                self.last_bearing_deg = None;
                self.last_speed_mps = None;
                let _ = monotonic_ms;
                true
            }
            TrackingState::Acquiring | TrackingState::Recording | TrackingState::Paused | TrackingState::SignalLost => {
                // Idempotent repeated Start
                false
            }
            TrackingState::Interrupted | TrackingState::Saving => false,
        }
    }

    pub fn pause(&mut self, monotonic_ms: i64) -> bool {
        self.cmd_seq += 1;
        match self.state {
            TrackingState::Recording | TrackingState::SignalLost => {
                self.flush_active_window(monotonic_ms);
                self.state = TrackingState::Paused;
                true
            }
            TrackingState::Acquiring => {
                self.state = TrackingState::Paused;
                true
            }
            _ => false,
        }
    }

    pub fn resume(&mut self, monotonic_ms: i64) -> bool {
        self.cmd_seq += 1;
        match self.state {
            TrackingState::Paused => {
                self.open_new_segment_on_next_fix = self.segment_count > 0;
                if self.segment_count > 0 {
                    self.state = TrackingState::Recording;
                    self.active_window_start_ms = Some(monotonic_ms);
                } else {
                    self.state = TrackingState::Acquiring;
                    self.active_window_start_ms = None;
                }
                true
            }
            _ => false,
        }
    }

    /// Idempotent Finish: transitions to Saving -> Saved cleanly.
    pub fn finish(&mut self, monotonic_ms: i64) -> bool {
        self.cmd_seq += 1;
        match self.state {
            TrackingState::Acquiring
            | TrackingState::Recording
            | TrackingState::Paused
            | TrackingState::SignalLost
            | TrackingState::Interrupted => {
                if self.state == TrackingState::Recording || self.state == TrackingState::SignalLost {
                    self.flush_active_window(monotonic_ms);
                }
                self.state = TrackingState::Saving;
                self.state = TrackingState::Saved;
                true
            }
            TrackingState::Saving => {
                self.state = TrackingState::Saved;
                false
            }
            TrackingState::Saved | TrackingState::Idle => false,
        }
    }

    pub fn reset_to_idle(&mut self) {
        self.cmd_seq += 1;
        self.state = TrackingState::Idle;
        self.active_window_start_ms = None;
    }

    pub fn recover_interrupted(&mut self, action: RecoveryAction, monotonic_ms: i64) -> bool {
        self.cmd_seq += 1;
        if self.state != TrackingState::Interrupted {
            return false;
        }
        match action {
            RecoveryAction::ResumeNewSegment => {
                self.open_new_segment_on_next_fix = self.segment_count > 0;
                // Do not count unobserved downtime; active clock restarts from current monotonic_ms
                self.last_fix_monotonic_ms = None;
                if self.segment_count > 0 {
                    self.state = TrackingState::Recording;
                    self.active_window_start_ms = Some(monotonic_ms);
                } else {
                    self.state = TrackingState::Acquiring;
                    self.active_window_start_ms = None;
                }
                true
            }
            RecoveryAction::SavePartial => {
                self.state = TrackingState::Saving;
                self.state = TrackingState::Saved;
                true
            }
            RecoveryAction::Discard => {
                self.session_id.clear();
                self.distance_m = 0.0;
                self.active_ms = 0;
                self.segment_count = 0;
                self.next_point_seq = 0;
                self.last_anchor = None;
                self.state = TrackingState::Idle;
                true
            }
        }
    }

    pub fn tick(&mut self, monotonic_ms: i64) {
        if self.state == TrackingState::Recording {
            if let Some(last_m) = self.last_fix_monotonic_ms {
                if monotonic_ms > last_m && (monotonic_ms - last_m) > self.config.signal_lost_ms {
                    self.flush_active_window(last_m + self.config.signal_lost_ms);
                    self.state = TrackingState::SignalLost;
                }
            }
        }
    }

    pub fn ingest_batch(&mut self, fixes: &[GpsFix]) -> IngestResult {
        let mut appended = Vec::new();
        let mut rejected = 0u32;
        for fix in fixes {
            if let Some(pt) = self.ingest_fix(*fix) {
                appended.push(pt);
            } else {
                rejected += 1;
            }
        }
        IngestResult {
            snapshot: self.snapshot(fixes.last().map(|f| f.monotonic_ms)),
            appended_points: appended,
            rejected_count: rejected,
        }
    }

    pub fn ingest_fix(&mut self, fix: GpsFix) -> Option<TrackPoint> {
        // Ignore fixes when not actively collecting
        if !matches!(
            self.state,
            TrackingState::Acquiring | TrackingState::Recording | TrackingState::SignalLost
        ) {
            return None;
        }

        // Validate finite values, coordinate bounds, and horizontal accuracy
        if !fix.lat.is_finite()
            || !fix.lon.is_finite()
            || !fix.accuracy_m.is_finite()
            || fix.lat < -90.0
            || fix.lat > 90.0
            || fix.lon < -180.0
            || fix.lon > 180.0
            || fix.accuracy_m < 0.0
            || fix.accuracy_m > self.config.max_accuracy_m
            || fix.monotonic_ms < 0
        {
            return None;
        }

        // Reject duplicate or stale timestamps (never regress monotonic clock)
        if let Some(prev_mono) = self.last_fix_monotonic_ms {
            if fix.monotonic_ms <= prev_mono {
                return None;
            }
        }
        if let Some(ref anchor) = self.last_anchor {
            if fix.monotonic_ms <= anchor.monotonic_ms {
                return None;
            }
        }

        // First reliable fix ever in this session
        if self.last_anchor.is_none() || self.segment_count == 0 {
            self.state = TrackingState::Recording;
            self.segment_count = 1;
            self.current_segment = 0;
            self.open_new_segment_on_next_fix = false;
            self.active_window_start_ms = Some(fix.monotonic_ms);
            self.last_anchor = Some(fix);
            self.last_fix_monotonic_ms = Some(fix.monotonic_ms);
            self.last_bearing_deg = fix.bearing_deg;
            self.last_speed_mps = fix.speed_mps;
            return Some(self.make_track_point(fix));
        }

        let anchor = self.last_anchor.unwrap();
        let prev_signal_ms = self.last_fix_monotonic_ms.unwrap_or(anchor.monotonic_ms);
        let dt_signal_ms = fix.monotonic_ms - prev_signal_ms;
        // A jitter sample keeps the signal alive without moving the distance
        // anchor. Inferred speed must use the same interval as distance.
        let anchor_s = (fix.monotonic_ms - anchor.monotonic_ms) as f64 / 1000.0;

        // If resuming from Pause/Interrupted OR long outage > max_gap_ms -> fresh segment, 0 bridge distance
        if self.open_new_segment_on_next_fix || dt_signal_ms > self.config.max_gap_ms {
            if !self.open_new_segment_on_next_fix && dt_signal_ms > self.config.max_gap_ms {
                // Do not count unobserved gap time beyond the anchor or signal_lost cap
                if self.state == TrackingState::Recording {
                    let cap_end = (prev_signal_ms + self.config.signal_lost_ms).min(fix.monotonic_ms);
                    self.flush_active_window(cap_end);
                }
            }
            self.current_segment += 1;
            self.segment_count += 1;
            self.open_new_segment_on_next_fix = false;
            self.state = TrackingState::Recording;
            self.active_window_start_ms = Some(fix.monotonic_ms);
            self.last_anchor = Some(fix);
            self.last_fix_monotonic_ms = Some(fix.monotonic_ms);
            self.last_bearing_deg = fix.bearing_deg;
            self.last_speed_mps = fix.speed_mps;
            return Some(self.make_track_point(fix));
        }

        // Recovering from brief SignalLost within max_gap_ms
        if self.state == TrackingState::SignalLost {
            self.state = TrackingState::Recording;
            self.active_window_start_ms = Some(fix.monotonic_ms);
        }

        // Distance from last trustworthy anchor (antimeridian-safe)
        let dist_m = haversine_m(anchor.lat, anchor.lon, fix.lat, fix.lon);
        // Do not let a long stationary spell authorize a jump. The last
        // suppressed heartbeat lies within the retained jitter radius.
        let jitter_floor_m = (fix.accuracy_m * 0.6).max(3.0);
        let signal_s = dt_signal_ms as f64 / 1000.0;
        let limit = self.profile.max_speed_mps();
        let max_allowed_m = (anchor_s * limit).min(signal_s * limit + jitter_floor_m)
            + fix.accuracy_m;
        if dist_m > max_allowed_m {
            // Isolated outlier: reject and retain last trustworthy anchor!
            // Advance last_fix_monotonic_ms only if needed? No, keep anchor timestamp for real motion delta.
            return None;
        }

        // Advance active clock up to this valid fix
        self.advance_active_to(fix.monotonic_ms);
        self.last_fix_monotonic_ms = Some(fix.monotonic_ms);

        // Distinguish stationary jitter from slow walking
        if dist_m < jitter_floor_m {
            // Stationary/jitter: 0 m added, anchor retained so multi-step jitter does not drift
            self.last_speed_mps = fix.speed_mps.or(Some(0.0));
            return None;
        }

        // Valid movement beyond jitter floor
        self.distance_m += dist_m;
        let computed_bearing = fix
            .bearing_deg
            .filter(|b| b.is_finite())
            .unwrap_or_else(|| bearing_deg(anchor.lat, anchor.lon, fix.lat, fix.lon));
        let computed_speed = fix
            .speed_mps
            .filter(|s| s.is_finite() && *s >= 0.0)
            .unwrap_or_else(|| dist_m / anchor_s.max(0.1));

        self.last_bearing_deg = Some(computed_bearing);
        self.last_speed_mps = Some(computed_speed);
        self.last_anchor = Some(fix);
        Some(self.make_track_point(fix))
    }

    fn flush_active_window(&mut self, end_monotonic_ms: i64) {
        if let Some(start) = self.active_window_start_ms.take() {
            if end_monotonic_ms > start {
                self.active_ms += end_monotonic_ms - start;
            }
        }
    }

    fn advance_active_to(&mut self, monotonic_ms: i64) {
        if let Some(start) = self.active_window_start_ms {
            if monotonic_ms > start {
                self.active_ms += monotonic_ms - start;
                self.active_window_start_ms = Some(monotonic_ms);
            }
        } else {
            self.active_window_start_ms = Some(monotonic_ms);
        }
    }

    fn make_track_point(&mut self, fix: GpsFix) -> TrackPoint {
        let seq = self.next_point_seq;
        self.next_point_seq += 1;
        TrackPoint {
            trip_id: self.session_id.clone(),
            seq,
            segment_idx: self.current_segment,
            monotonic_ms: fix.monotonic_ms,
            utc_ms: fix.utc_ms,
            lat: fix.lat,
            lon: fix.lon,
            accuracy_m: fix.accuracy_m,
            speed_mps: self.last_speed_mps,
            bearing_deg: self.last_bearing_deg,
            cum_distance_m: self.distance_m,
        }
    }

    pub fn snapshot(&self, current_monotonic_ms: Option<i64>) -> SessionSnapshot {
        let mut live_active_ms = self.active_ms;
        if self.state == TrackingState::Recording {
            if let (Some(start), Some(now)) = (self.active_window_start_ms, current_monotonic_ms) {
                if now > start {
                    live_active_ms += now - start;
                }
            }
        }
        let active_s = live_active_ms as f64 / 1000.0;
        let valid_metrics = active_s > 0.0 && self.distance_m >= self.config.min_valid_distance_m;
        let avg_speed_kmh = if valid_metrics {
            Some(3.6 * self.distance_m / active_s)
        } else {
            None
        };
        let walk_pace_min_per_km = if valid_metrics {
            Some((active_s / 60.0) / (self.distance_m / 1000.0))
        } else {
            None
        };
        SessionSnapshot {
            session_id: self.session_id.clone(),
            cmd_seq: self.cmd_seq,
            state: self.state,
            profile: self.profile,
            distance_m: self.distance_m,
            active_ms: live_active_ms,
            segment_count: self.segment_count,
            point_count: self.next_point_seq,
            avg_speed_kmh,
            walk_pace_min_per_km,
            last_lat: self.last_anchor.map(|a| a.lat),
            last_lon: self.last_anchor.map(|a| a.lon),
            last_accuracy_m: self.last_anchor.map(|a| a.accuracy_m),
            last_bearing_deg: self.last_bearing_deg,
            last_speed_mps: self.last_speed_mps,
            last_fix_ms: self.last_anchor.map(|x|x.monotonic_ms),
            has_reliable_fix: self.last_anchor.is_some(),
            started_utc_ms: self.started_utc_ms,
        }
    }
}
