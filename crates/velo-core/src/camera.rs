use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

use crate::geo::{shortest_angle_delta, wgs84_to_mercator01};
use crate::tracking::TravelProfile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraMode {
    Mode2D,
    Mode3D,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafeInsetsDp {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraPose {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    pub pitch: f64,
    pub bearing: f64,
    pub padding_top_dp: f64,
    pub padding_bottom_dp: f64,
    pub padding_left_dp: f64,
    pub padding_right_dp: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraController {
    pub mode: CameraMode,
    pub follow: bool,
    pub generation: u64,
    pub pose: CameraPose,
    saved_stack: Vec<(CameraPose, CameraMode, bool)>,
}

impl Default for CameraController {
    fn default() -> Self {
        Self {
            mode: CameraMode::Mode3D,
            follow: false,
            generation: 1,
            pose: CameraPose {
                lat: 14.2,
                lon: 109.2,
                zoom: 4.9,
                pitch: 0.0,
                bearing: 0.0,
                padding_top_dp: 0.0,
                padding_bottom_dp: 0.0,
                padding_left_dp: 0.0,
                padding_right_dp: 0.0,
            },
            saved_stack: Vec::new(),
        }
    }
}

/// Smooth heading over shortest arc. Freezes noisy stationary heading.
pub fn smooth_heading(
    current_bearing: f64,
    target_bearing: Option<f64>,
    speed_mps: Option<f64>,
    accuracy_m: f64,
    alpha: f64,
) -> f64 {
    let stationary = speed_mps.map(|s| s < 0.6).unwrap_or(true);
    if stationary || accuracy_m > 25.0 {
        return current_bearing.rem_euclid(360.0);
    }
    let Some(target) = target_bearing.filter(|b| b.is_finite()) else {
        return current_bearing.rem_euclid(360.0);
    };
    let delta = shortest_angle_delta(current_bearing, target);
    (current_bearing + delta * alpha.clamp(0.0, 1.0)).rem_euclid(360.0)
}

/// Places position marker around 60% down the unobstructed map area.
pub fn compute_follow_padding_dp(
    viewport_h_dp: f64,
    top_inset_dp: f64,
    bottom_panel_dp: f64,
) -> (f64, f64) {
    let unobstructed = (viewport_h_dp - top_inset_dp - bottom_panel_dp).max(120.0);
    // In MapLibre, center sits at top + (h - top - bottom)/2.
    // To place marker at 60% down the unobstructed region (0.60 * unobstructed from top_inset_dp):
    // top_pad - bottom_pad = 0.20 * unobstructed => extra top padding shifts center down!
    let top_pad = top_inset_dp + 0.20 * unobstructed;
    let bottom_pad = bottom_panel_dp;
    (top_pad, bottom_pad)
}

pub fn default_zoom_pitch(profile: TravelProfile, mode: CameraMode) -> (f64, f64) {
    match (profile, mode) {
        (TravelProfile::Walk, CameraMode::Mode3D) => (17.5, 48.0),
        (TravelProfile::Bike, CameraMode::Mode3D) => (16.8, 52.0),
        (TravelProfile::Walk, CameraMode::Mode2D) => (17.5, 0.0),
        (TravelProfile::Bike, CameraMode::Mode2D) => (16.8, 0.0),
    }
}

impl CameraController {
    pub fn on_user_gesture(&mut self) -> u64 {
        self.follow = false;
        self.generation += 1;
        self.generation
    }

    pub fn toggle_mode(&mut self, profile: TravelProfile) -> CameraMode {
        self.mode = match self.mode {
            CameraMode::Mode2D => CameraMode::Mode3D,
            CameraMode::Mode3D => CameraMode::Mode2D,
        };
        let (_, pitch) = default_zoom_pitch(profile, self.mode);
        self.pose.pitch = pitch;
        self.generation += 1;
        self.mode
    }

    pub fn recenter(
        &mut self,
        lat: f64,
        lon: f64,
        bearing: Option<f64>,
        profile: TravelProfile,
        viewport_h_dp: f64,
        insets: &SafeInsetsDp,
    ) -> CameraPose {
        self.follow = true;
        self.generation += 1;
        let (zoom, pitch) = default_zoom_pitch(profile, self.mode);
        let (pad_top, pad_bot) = compute_follow_padding_dp(viewport_h_dp, insets.top, insets.bottom);
        self.pose = CameraPose {
            lat,
            lon,
            zoom,
            pitch,
            bearing: bearing.unwrap_or(self.pose.bearing).rem_euclid(360.0),
            padding_top_dp: pad_top,
            padding_bottom_dp: pad_bot,
            padding_left_dp: insets.left,
            padding_right_dp: insets.right,
        };
        self.pose.clone()
    }

    pub fn update_follow(
        &mut self,
        lat: f64,
        lon: f64,
        target_bearing: Option<f64>,
        speed_mps: Option<f64>,
        accuracy_m: f64,
        profile: TravelProfile,
        viewport_h_dp: f64,
        insets: &SafeInsetsDp,
    ) -> Option<CameraPose> {
        if !self.follow {
            return None;
        }
        let (zoom, pitch) = default_zoom_pitch(profile, self.mode);
        let (pad_top, pad_bot) = compute_follow_padding_dp(viewport_h_dp, insets.top, insets.bottom);
        let next_bearing = if self.mode == CameraMode::Mode2D {
            0.0
        } else {
            smooth_heading(self.pose.bearing, target_bearing, speed_mps, accuracy_m, 0.35)
        };
        self.pose = CameraPose {
            lat,
            lon,
            zoom,
            pitch,
            bearing: next_bearing,
            padding_top_dp: pad_top,
            padding_bottom_dp: pad_bot,
            padding_left_dp: insets.left,
            padding_right_dp: insets.right,
        };
        Some(self.pose.clone())
    }

    pub fn push_and_frame_vietnam(
        &mut self,
        viewport_w_dp: f64,
        viewport_h_dp: f64,
        insets: &SafeInsetsDp,
    ) -> CameraPose {
        self.saved_stack.push((self.pose.clone(), self.mode, self.follow));
        self.follow = false;
        self.generation += 1;
        self.pose = compute_vietnam_overview_camera(viewport_w_dp, viewport_h_dp, insets);
        self.pose.clone()
    }

    pub fn pop_previous(&mut self) -> Option<(CameraPose, CameraMode, bool)> {
        let prev = self.saved_stack.pop()?;
        self.pose = prev.0.clone();
        self.mode = prev.1;
        self.follow = prev.2;
        self.generation += 1;
        Some(prev)
    }

    pub fn has_saved_camera(&self) -> bool {
        !self.saved_stack.is_empty()
    }
}

/// Computes exact camera framing Vietnam mainland + Quần đảo Hoàng Sa + Quần đảo Trường Sa
/// inside the unobstructed safe-area rectangle.
/// Bounds: lon [102.1, 117.35], lat [6.5, 23.4] (with coastal + label margin).
pub fn compute_vietnam_overview_camera(
    viewport_w_dp: f64,
    viewport_h_dp: f64,
    insets: &SafeInsetsDp,
) -> CameraPose {
    // Verified extent covering mainland (102.15..109.47 E, 8.55..23.39 N),
    // Quần đảo Hoàng Sa (111.00..113.00 E, 15.75..17.25 N),
    // Quần đảo Trường Sa (111.50..117.33 E, 6.50..12.00 N),
    // plus label safety margin on East & South so multi-line archipelago labels never clip!
    let min_lon = 102.0;
    let max_lon = 117.6;
    let min_lat = 6.2;
    let max_lat = 23.6;

    let (x0, y1) = wgs84_to_mercator01(min_lat, min_lon);
    let (x1, y0) = wgs84_to_mercator01(max_lat, max_lon);
    let dx = (x1 - x0).abs().max(1e-6);
    let dy = (y1 - y0).abs().max(1e-6);

    let safe_w = (viewport_w_dp - insets.left - insets.right).max(160.0);
    let safe_h = (viewport_h_dp - insets.top - insets.bottom).max(200.0);

    // MapLibre uses 512 px/dp world tile size at z=0
    let scale_x = safe_w / (dx * 512.0);
    let scale_y = safe_h / (dy * 512.0);
    let zoom = (scale_x.min(scale_y)).log2().clamp(3.2, 6.5);

    let cx = 0.5 * (x0 + x1);
    let cy = 0.5 * (y0 + y1);
    let center_lon = cx * 360.0 - 180.0;
    let center_lat = (PI * (1.0 - 2.0 * cy)).sinh().atan().to_degrees();

    CameraPose {
        lat: center_lat,
        lon: center_lon,
        zoom,
        pitch: 0.0,
        bearing: 0.0,
        padding_top_dp: insets.top,
        padding_bottom_dp: insets.bottom,
        padding_left_dp: insets.left,
        padding_right_dp: insets.right,
    }
}

/// Projects (lat, lon) onto screen coordinates (dp) matching MapLibre's padded camera center.
pub fn project_wgs84_to_dp(
    lat: f64,
    lon: f64,
    pose: &CameraPose,
    viewport_w_dp: f64,
    viewport_h_dp: f64,
) -> (f64, f64) {
    let world_size = 512.0 * 2.0_f64.powf(pose.zoom);
    let (cx01, cy01) = wgs84_to_mercator01(pose.lat, pose.lon);
    let (px01, py01) = wgs84_to_mercator01(lat, lon);

    let center_screen_x = pose.padding_left_dp
        + (viewport_w_dp - pose.padding_left_dp - pose.padding_right_dp) * 0.5;
    let center_screen_y = pose.padding_top_dp
        + (viewport_h_dp - pose.padding_top_dp - pose.padding_bottom_dp) * 0.5;

    let mut dx = (px01 - cx01) * world_size;
    let dy = (py01 - cy01) * world_size;

    // Account for camera bearing rotation around center
    if pose.bearing.abs() > 1e-4 {
        let rad = -pose.bearing.to_radians();
        let rx = dx * rad.cos() - dy * rad.sin();
        let ry = dx * rad.sin() + dy * rad.cos();
        dx = rx;
        return (center_screen_x + dx, center_screen_y + ry);
    }
    (center_screen_x + dx, center_screen_y + dy)
}
