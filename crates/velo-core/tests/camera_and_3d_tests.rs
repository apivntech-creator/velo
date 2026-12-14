use std::path::PathBuf;
use velo_core::camera::{smooth_heading, CameraController, CameraMode, SafeInsetsDp};
use velo_core::geometry3d::{group_mvt_polygons, process_tile_3d, DetailTier};
use velo_core::tracking::TravelProfile;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn test_camera_heading_wrap_freeze_and_modes() {
    // 359 -> 1 wraps smoothly via +2 deg, NOT -358 deg
    let b1 = smooth_heading(359.0, Some(1.0), Some(2.0), 5.0, 0.5);
    assert!((b1 - 0.0).abs() < 1e-6 || (b1 - 360.0).abs() < 1e-6, "got {b1}");

    // 1 -> 359 wraps smoothly via -2 deg -> 0 deg
    let b2 = smooth_heading(1.0, Some(359.0), Some(2.0), 5.0, 0.5);
    assert!((b2 - 0.0).abs() < 1e-6 || (b2 - 360.0).abs() < 1e-6, "got {b2}");

    // Stationary noisy heading freezes
    let frozen = smooth_heading(118.0, Some(260.0), Some(0.2), 5.0, 0.5);
    assert!((frozen - 118.0).abs() < 1e-6);

    // 2D mode preservation and gesture release / recenter
    let mut cam = CameraController::default();
    let insets = SafeInsetsDp {
        top: 100.0,
        bottom: 180.0,
        left: 12.0,
        right: 12.0,
    };
    let pose3d = cam.recenter(21.03155, 105.8525, Some(118.0), TravelProfile::Walk, 915.0, &insets);
    assert_eq!(pose3d.pitch, 48.0);
    assert!(cam.follow);

    cam.toggle_mode(TravelProfile::Walk);
    assert_eq!(cam.mode, CameraMode::Mode2D);
    assert_eq!(cam.pose.pitch, 0.0);

    let g1 = cam.generation;
    let g2 = cam.on_user_gesture();
    assert!(!cam.follow);
    assert!(g2 > g1);

    // Push Toàn Việt Nam & return preserves prior camera & 2D choice
    cam.push_and_frame_vietnam(412.0, 915.0, &insets);
    assert!(cam.has_saved_camera());
    let popped = cam.pop_previous().unwrap();
    assert_eq!(popped.1, CameraMode::Mode2D);
}

#[test]
fn test_mvt_holes_and_3d_detail_budget_on_seed_tile() {
    // Polygon with exterior CW and interior hole CCW in MVT space
    let ext = vec![(0, 0), (100, 0), (100, 100), (0, 100), (0, 0)];
    let hole = vec![(25, 25), (25, 75), (75, 75), (75, 25), (25, 25)];
    let grouped = group_mvt_polygons(&[ext, hole]);
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].len(), 2, "Must preserve polygon hole");

    let tile_bytes = std::fs::read(repo_root().join("Neon/seed/13009-7212.pbf")).unwrap();

    // Detail budget: view_zoom 14.5 returns empty overlays (base buildings handled by vector style)
    let out_z14 = process_tile_3d(&tile_bytes, 14, 13009, 7212, 14.5, false, DetailTier::Full, None);
    assert_eq!(out_z14.building_count, 0);

    // view_zoom 16.5 Full generates roofs + shadows + foliage, no facades
    let out_z16 = process_tile_3d(&tile_bytes, 14, 13009, 7212, 16.5, false, DetailTier::Full, None);
    assert!(out_z16.building_count > 10);
    assert!(out_z16.roofs_geojson.contains("Polygon"));
    assert!(out_z16.shadows_geojson.contains("Polygon"));
    assert!(!out_z16.facades_geojson.contains("Polygon"));
    // Verify coordinates project to Hanoi (~21.02..21.04 N, ~105.84..105.87 E)
    assert!(out_z16.roofs_geojson.contains("105.8"));

    // view_zoom 17.5 Night generates restrained amber facades (#FFD591)
    let out_z17_night = process_tile_3d(&tile_bytes, 14, 13009, 7212, 17.5, true, DetailTier::Full, None);
    assert!(out_z17_night.facades_geojson.contains("#FFD591"));
    assert!(!out_z17_night.shadows_geojson.contains("Polygon")); // no daylight shadows at night
}
