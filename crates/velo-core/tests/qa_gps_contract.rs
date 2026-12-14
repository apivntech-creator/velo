use serde_json::Value;
use std::path::PathBuf;
use velo_core::geo::{haversine_m, legacy_segment};
use velo_core::gpx::export_gpx;
use velo_core::replay::ReplayEngine;
use velo_core::tracking::{
    GpsFix, RecoveryAction, TrackPoint, TrackingConfig, TrackingEngine, TrackingState,
    TravelProfile,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn test_qa_gps_contract_all_cases() {
    let path = repo_root().join("Neon").join("qa").join("gps.json");
    let raw = std::fs::read_to_string(&path).expect("read Neon/qa/gps.json");
    let json: Value = serde_json::from_str(&raw).expect("parse gps.json");
    let cases = json["cases"].as_array().expect("cases array");
    assert_eq!(cases.len(), 8);

    for case in cases {
        let arr = case.as_array().unwrap();
        let id = arr[0].as_str().unwrap();
        let events = arr[1].as_array().unwrap();
        let min_m = arr[2].as_f64().unwrap();
        let max_m = arr[3].as_f64().unwrap();
        let expected_segs = arr[4].as_u64().unwrap() as u32;

        let mut engine = TrackingEngine::new(TrackingConfig::default());
        assert!(engine.start("qa-trip".into(), TravelProfile::Walk, 0, 1_700_000_000_000));

        let mut last_mono_ms = 0i64;
        for ev in events {
            let e = ev.as_array().unwrap();
            let mono_ms = (e[0].as_f64().unwrap() * 1000.0).round() as i64;
            last_mono_ms = last_mono_ms.max(mono_ms);
            if let Some(action) = e[1].as_str() {
                match action {
                    "pause" => {
                        engine.pause(mono_ms);
                    }
                    "resume" => {
                        engine.resume(mono_ms);
                    }
                    other => panic!("unexpected action {other}"),
                }
            } else {
                let lat = e[1].as_f64().unwrap();
                let lon = e[2].as_f64().unwrap();
                let acc = e[3].as_f64().unwrap();
                engine.ingest_fix(GpsFix {
                    monotonic_ms: mono_ms,
                    utc_ms: 1_700_000_000_000 + mono_ms,
                    lat,
                    lon,
                    accuracy_m: acc,
                    speed_mps: None,
                    bearing_deg: None,
                });
            }
        }
        engine.finish(last_mono_ms);
        let snap = engine.snapshot(Some(last_mono_ms));
        assert!(
            snap.distance_m >= min_m && snap.distance_m <= max_m,
            "case '{id}': distance {} not in [{min_m}, {max_m}]",
            snap.distance_m
        );
        assert_eq!(
            snap.segment_count, expected_segs,
            "case '{id}': segment_count {} != {expected_segs}",
            snap.segment_count
        );
    }
}

#[test]
fn test_legacy_seed_core_baseline_and_nan_guards() {
    // Regression baseline matching Neon/seed/core.rs
    assert_eq!(legacy_segment(21.0, 105.0, 21.0001, 105.0, 10.0, 40.0, 0), -1.0);
    assert_eq!(legacy_segment(21.0, 105.0, 21.02, 105.0, 1.0, 4.0, 0), -2.0);
    assert_eq!(legacy_segment(21.0, 105.0, 21.00001, 105.0, 5.0, 4.0, 0), 0.0);
    let m = legacy_segment(21.0, 105.0, 21.00009, 105.0, 10.0, 4.0, 0);
    assert!((m - 10.0).abs() < 0.2);

    // Engine NaN, invalid coordinate, idempotency, and active metrics
    let mut eng = TrackingEngine::new(TrackingConfig::default());
    assert!(eng.start("s1".into(), TravelProfile::Walk, 1000, 1_700_000_001_000));
    assert!(!eng.start("s1".into(), TravelProfile::Walk, 1001, 1_700_000_001_001)); // idempotent

    // Before first valid fix, metrics are None
    let s0 = eng.snapshot(Some(1000));
    assert_eq!(s0.state, TrackingState::Acquiring);
    assert!(s0.avg_speed_kmh.is_none());
    assert!(s0.walk_pace_min_per_km.is_none());

    // Reject NaN and out-of-range lat
    assert!(eng
        .ingest_fix(GpsFix {
            monotonic_ms: 2000,
            utc_ms: 1_700_000_002_000,
            lat: f64::NAN,
            lon: 105.0,
            accuracy_m: 4.0,
            speed_mps: None,
            bearing_deg: None,
        })
        .is_none());
    assert!(eng
        .ingest_fix(GpsFix {
            monotonic_ms: 3000,
            utc_ms: 1_700_000_003_000,
            lat: 91.0,
            lon: 105.0,
            accuracy_m: 4.0,
            speed_mps: None,
            bearing_deg: None,
        })
        .is_none());

    // Antimeridian crossing directly
    let d_anti = haversine_m(0.0, 179.99995, 0.0, -179.99995);
    assert!((d_anti - 11.12).abs() < 0.2);

    // Finish idempotency
    assert!(eng.finish(5000));
    assert!(!eng.finish(6000));
}

#[test]
fn test_30min_lock_recovery_and_10k_replay_and_gpx() {
    let mut eng = TrackingEngine::new(TrackingConfig::default());
    eng.start("trip-long".into(), TravelProfile::Bike, 0, 1_700_000_000_000);

    let mut all_points: Vec<TrackPoint> = Vec::new();
    // 30 minutes (1800s) of 1Hz cycling fixes -> 1801 fixes, plus scaled 10,000 point replay test
    for s in 0..=1800i64 {
        let lat = 21.02 + (s as f64) * 0.00003; // ~3.34 m/s
        if let Some(pt) = eng.ingest_fix(GpsFix {
            monotonic_ms: s * 1000,
            utc_ms: 1_700_000_000_000 + s * 1000,
            lat,
            lon: 105.85,
            accuracy_m: 4.0,
            speed_mps: Some(3.34),
            bearing_deg: Some(0.0),
        }) {
            all_points.push(pt);
        }
    }
    let snap = eng.snapshot(Some(1_800_000));
    assert_eq!(snap.active_ms, 1_800_000);
    assert!(snap.distance_m > 5900.0 && snap.distance_m < 6100.0);
    let speed = snap.avg_speed_kmh.unwrap();
    assert!((speed - 3.6 * snap.distance_m / 1800.0).abs() < 1e-6);

    // Simulate process death & recovery with checkpoint
    let cp = eng.to_checkpoint();
    let mut recovered = TrackingEngine::from_checkpoint(TrackingConfig::default(), cp);
    assert_eq!(recovered.snapshot(None).state, TrackingState::Interrupted);
    assert!(recovered.recover_interrupted(RecoveryAction::ResumeNewSegment, 2_500_000));
    // First fix after recovery starts segment 2 without bridging
    let pt2 = recovered
        .ingest_fix(GpsFix {
            monotonic_ms: 2_505_000,
            utc_ms: 1_700_002_505_000,
            lat: 21.08,
            lon: 105.86,
            accuracy_m: 4.0,
            speed_mps: Some(4.0),
            bearing_deg: Some(45.0),
        })
        .unwrap();
    assert_eq!(pt2.segment_idx, 1);
    all_points.push(pt2);

    // Segmented GPX export must contain 2 <trkseg> blocks
    let gpx = export_gpx("Chuyến đi Hồ Gươm", TravelProfile::Bike, &all_points);
    assert_eq!(gpx.matches("<trkseg>").count(), 2);
    assert_eq!(gpx.matches("</trkseg>").count(), 2);

    // 10,000-point replay benchmark & gap safety
    let mut big_pts = Vec::with_capacity(10_000);
    for i in 0..10_000u64 {
        big_pts.push(TrackPoint {
            trip_id: "r10k".into(),
            seq: i,
            segment_idx: if i < 5000 { 0 } else { 1 },
            monotonic_ms: (i as i64) * 1000 + if i >= 5000 { 300_000 } else { 0 },
            utc_ms: 1_700_000_000_000 + (i as i64) * 1000,
            lat: 21.0 + (i as f64) * 0.00001,
            lon: 105.85,
            accuracy_m: 4.0,
            speed_mps: Some(1.1),
            bearing_deg: Some(0.0),
            cum_distance_m: (i as f64) * 1.11,
        });
    }
    let replay = ReplayEngine::new(big_pts);
    // Unobserved 300s gap must NOT be included in total_active_ms
    assert_eq!(replay.total_active_ms(), 9_998_000);
    let f_mid = replay.frame_at_active_ms(4_998_500).unwrap();
    assert_eq!(f_mid.segment_idx, 0);
    let f_seg1 = replay.frame_at_active_ms(4_999_500).unwrap();
    assert_eq!(f_seg1.segment_idx, 1);
    let f_end = replay.frame_at_active_ms(9_998_000).unwrap();
    assert!(f_end.finished);
}
