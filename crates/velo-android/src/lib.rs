use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jdouble, jdoubleArray, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use sha2::{Digest, Sha256};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use velo_core::camera::{compute_follow_padding_dp, compute_vietnam_overview_camera, smooth_heading, SafeInsetsDp};
use velo_core::geometry3d::{process_tile_3d, DetailTier};
use velo_core::gpx::export_gpx;
use velo_core::replay::ReplayEngine;
use velo_core::routing::{RouteMatcher, RouteResult, RoutingGraph};
use velo_core::tracking::{
    CheckpointData, GpsFix, RecoveryAction, TrackPoint, TrackingConfig, TrackingEngine,
    TravelProfile,
};
use velo_core::vietnam::{
    build_search_index, is_open_sea_route, parse_islands_geojson, search_places,
    validate_vietnam_dataset, IslandFeature, SearchPlace,
};

struct GlobalState {
    islands: Vec<IslandFeature>,
    search_index: Vec<SearchPlace>,
    graph: Option<RoutingGraph>,
}

static GLOBAL: OnceLock<Mutex<GlobalState>> = OnceLock::new();

fn global_state() -> &'static Mutex<GlobalState> {
    GLOBAL.get_or_init(|| {
        Mutex::new(GlobalState {
            islands: Vec::new(),
            search_index: Vec::new(),
            graph: None,
        })
    })
}

fn jstr(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s)
        .map(|js| js.into())
        .map_err(|e| format!("JString error: {e}"))
}

fn to_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    match env.new_string(s) {
        Ok(js) => js.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn err_json(msg: &str) -> String {
    serde_json::json!({"ok": false, "error": msg}).to_string()
}

fn parse_profile(p: &str) -> TravelProfile {
    if p.eq_ignore_ascii_case("bike") {
        TravelProfile::Bike
    } else {
        TravelProfile::Walk
    }
}

fn run_str<F>(env: &mut JNIEnv, f: F) -> jstring
where
    F: FnOnce(&mut JNIEnv) -> Result<String, String>,
{
    let res = catch_unwind(AssertUnwindSafe(|| f(env)));
    let out = match res {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => err_json(&e),
        Err(_) => err_json("rust_panic"),
    };
    to_jstring(env, &out)
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeInit(
    mut env: JNIEnv,
    _cls: JClass,
    vn_islands_json: JString,
    vn_cities_json: JString,
    hanoi_search_json: JString,
    route_graph_bytes: JByteArray,
) -> jstring {
    run_str(&mut env, |env| {
        let islands_s = jstr(env, &vn_islands_json)?;
        let cities_s = jstr(env, &vn_cities_json)?;
        let hanoi_s = jstr(env, &hanoi_search_json)?;

        let islands = parse_islands_geojson(&islands_s)?;
        let index = build_search_index(&islands_s, &cities_s, &hanoi_s);

        let graph = if !route_graph_bytes.is_null() {
            let bytes = env
                .convert_byte_array(&route_graph_bytes)
                .map_err(|e| format!("byte array: {e}"))?;
            if bytes.is_empty() {
                None
            } else {
                Some(RoutingGraph::from_bytes(&bytes)?)
            }
        } else {
            None
        };

        let (n_nodes, n_edges) = graph
            .as_ref()
            .map(|g| (g.nodes.len(), g.edges.len()))
            .unwrap_or((0, 0));

        let mut g = global_state().lock().map_err(|_| "mutex poisoned")?;
        g.islands = islands;
        g.search_index = index;
        g.graph = graph;

        Ok(serde_json::json!({
            "ok": true,
            "nodes": n_nodes,
            "edges": n_edges,
            "places": g.search_index.len()
        })
        .to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeValidateVietnam(
    mut env: JNIEnv,
    _cls: JClass,
    islands_json: JString,
) -> jstring {
    run_str(&mut env, |env| {
        let s = jstr(env, &islands_json)?;
        let report = validate_vietnam_dataset(&s, None);
        serde_json::to_string(&report).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeSha256(
    mut env: JNIEnv,
    _cls: JClass,
    bytes: JByteArray,
) -> jstring {
    run_str(&mut env, |env| {
        let raw = env
            .convert_byte_array(&bytes)
            .map_err(|e| format!("byte array: {e}"))?;
        let mut hasher = Sha256::new();
        hasher.update(&raw);
        let digest = hasher.finalize();
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        Ok(hex)
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeSearchPlaces(
    mut env: JNIEnv,
    _cls: JClass,
    query: JString,
    limit: jint,
) -> jstring {
    run_str(&mut env, |env| {
        let q = jstr(env, &query)?;
        let g = global_state().lock().map_err(|_| "mutex poisoned")?;
        let res = search_places(&q, &g.search_index, (limit.max(1) as usize).min(50));
        serde_json::to_string(&res).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeComputeRoute(
    mut env: JNIEnv,
    _cls: JClass,
    profile: JString,
    start_lat: jdouble,
    start_lon: jdouble,
    end_lat: jdouble,
    end_lon: jdouble,
) -> jstring {
    run_str(&mut env, |env| {
        let prof_s = jstr(env, &profile)?;
        let prof = parse_profile(&prof_s);
        let g = global_state().lock().map_err(|_| "mutex poisoned")?;

        if is_open_sea_route(start_lat, start_lon, end_lat, end_lon, &g.islands) {
            return Ok(serde_json::to_string(&RouteResult {
                ok: false,
                error_code: Some("open_sea".to_string()),
                message_vi: Some("Không thể định tuyến qua biển hoặc ra ngoài vùng phủ".to_string()),
                profile: prof,
                distance_m: 0.0,
                duration_s: 0.0,
                coordinates: Vec::new(),
                maneuvers: Vec::new(),
            })
            .unwrap());
        }

        let Some(ref graph) = g.graph else {
            return Ok(serde_json::to_string(&RouteResult {
                ok: false,
                error_code: Some("no_graph".to_string()),
                message_vi: Some("Chưa có dữ liệu định tuyến tại đây".to_string()),
                profile: prof,
                distance_m: 0.0,
                duration_s: 0.0,
                coordinates: Vec::new(),
                maneuvers: Vec::new(),
            })
            .unwrap());
        };

        let res = graph.route_coordinates(prof, start_lat, start_lon, end_lat, end_lon);
        serde_json::to_string(&res).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeMatcherCreate(
    mut env: JNIEnv,
    _cls: JClass,
    route_json: JString,
) -> jlong {
    let res = catch_unwind(AssertUnwindSafe(|| -> Result<jlong, String> {
        let s = jstr(&mut env, &route_json)?;
        let route: RouteResult = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        let m = Box::new(RouteMatcher::new(&route));
        Ok(Box::into_raw(m) as jlong)
    }));
    res.ok().and_then(|r| r.ok()).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeMatcherUpdate(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    monotonic_ms: jlong,
    lat: jdouble,
    lon: jdouble,
    accuracy_m: jdouble,
    has_heading: jboolean,
    heading_deg: jdouble,
) -> jstring {
    run_str(&mut env, |_| {
        if handle == 0 {
            return Err("null matcher handle".to_string());
        }
        let m = unsafe { &mut *(handle as *mut RouteMatcher) };
        let hdg = if has_heading == JNI_TRUE {
            Some(heading_deg)
        } else {
            None
        };
        let state = m.match_fix(monotonic_ms, lat, lon, accuracy_m, hdg);
        serde_json::to_string(&state).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeMatcherDestroy(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if handle != 0 {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            drop(Box::from_raw(handle as *mut RouteMatcher));
        }));
    }
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeTrackerCreate(
    mut env: JNIEnv,
    _cls: JClass,
    checkpoint_json: JString,
) -> jlong {
    let res = catch_unwind(AssertUnwindSafe(|| -> Result<jlong, String> {
        let eng = if checkpoint_json.is_null() {
            TrackingEngine::new(TrackingConfig::default())
        } else {
            let s = jstr(&mut env, &checkpoint_json)?;
            if s.trim().is_empty() {
                TrackingEngine::new(TrackingConfig::default())
            } else {
                let cp: CheckpointData = serde_json::from_str(&s).map_err(|e| e.to_string())?;
                TrackingEngine::from_checkpoint(TrackingConfig::default(), cp)
            }
        };
        Ok(Box::into_raw(Box::new(eng)) as jlong)
    }));
    res.ok().and_then(|r| r.ok()).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeTrackerCommand(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    cmd: JString,
    session_id: JString,
    profile: JString,
    monotonic_ms: jlong,
    utc_ms: jlong,
) -> jstring {
    run_str(&mut env, |env| {
        if handle == 0 {
            return Err("null tracker handle".to_string());
        }
        let eng = unsafe { &mut *(handle as *mut TrackingEngine) };
        let cmd_s = jstr(env, &cmd)?;
        let sid = jstr(env, &session_id)?;
        let prof = parse_profile(&jstr(env, &profile)?);

        match cmd_s.as_str() {
            "start" => {
                eng.start(sid, prof, monotonic_ms, utc_ms);
            }
            "pause" => {
                eng.pause(monotonic_ms);
            }
            "resume" => {
                eng.resume(monotonic_ms);
            }
            "finish" => {
                eng.finish(monotonic_ms);
            }
            "tick" => {
                eng.tick(monotonic_ms);
            }
            "set_profile" => {
                eng.set_profile(prof);
            }
            "recover_resume" => {
                eng.recover_interrupted(RecoveryAction::ResumeNewSegment, monotonic_ms);
            }
            "recover_save" => {
                eng.recover_interrupted(RecoveryAction::SavePartial, monotonic_ms);
            }
            "recover_discard" => {
                eng.recover_interrupted(RecoveryAction::Discard, monotonic_ms);
            }
            "reset" => {
                eng.reset_to_idle();
            }
            other => return Err(format!("unknown cmd: {other}")),
        }
        let snap = eng.snapshot(Some(monotonic_ms));
        serde_json::to_string(&snap).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeTrackerIngestBatch(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    fixes_json: JString,
) -> jstring {
    run_str(&mut env, |env| {
        if handle == 0 {
            return Err("null tracker handle".to_string());
        }
        let eng = unsafe { &mut *(handle as *mut TrackingEngine) };
        let s = jstr(env, &fixes_json)?;
        let fixes: Vec<GpsFix> = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        let res = eng.ingest_batch(&fixes);
        serde_json::to_string(&res).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeTrackerCheckpoint(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jstring {
    run_str(&mut env, |_| {
        if handle == 0 {
            return Err("null tracker handle".to_string());
        }
        let eng = unsafe { &*(handle as *const TrackingEngine) };
        serde_json::to_string(&eng.to_checkpoint()).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeTrackerSnapshot(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    monotonic_ms: jlong,
) -> jstring {
    run_str(&mut env, |_| {
        if handle == 0 {
            return Err("null tracker handle".to_string());
        }
        let eng = unsafe { &*(handle as *const TrackingEngine) };
        let now = if monotonic_ms >= 0 { Some(monotonic_ms) } else { None };
        serde_json::to_string(&eng.snapshot(now)).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeTrackerDestroy(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if handle != 0 {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            drop(Box::from_raw(handle as *mut TrackingEngine));
        }));
    }
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeCameraVietnamOverview(
    mut env: JNIEnv,
    _cls: JClass,
    width_dp: jdouble,
    height_dp: jdouble,
    top_dp: jdouble,
    bottom_dp: jdouble,
    left_dp: jdouble,
    right_dp: jdouble,
) -> jstring {
    run_str(&mut env, |_| {
        let pose = compute_vietnam_overview_camera(
            width_dp,
            height_dp,
            &SafeInsetsDp {
                top: top_dp,
                bottom: bottom_dp,
                left: left_dp,
                right: right_dp,
            },
        );
        serde_json::to_string(&pose).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeCameraSmoothHeading(
    _env: JNIEnv,
    _cls: JClass,
    current_deg: jdouble,
    has_target: jboolean,
    target_deg: jdouble,
    has_speed: jboolean,
    speed_mps: jdouble,
    accuracy_m: jdouble,
    alpha: jdouble,
) -> jdouble {
    catch_unwind(AssertUnwindSafe(|| {
        smooth_heading(
            current_deg,
            if has_target == JNI_TRUE { Some(target_deg) } else { None },
            if has_speed == JNI_TRUE { Some(speed_mps) } else { None },
            accuracy_m,
            alpha,
        )
    }))
    .unwrap_or(current_deg)
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeCameraFollowPadding(
    env: JNIEnv,
    _cls: JClass,
    height_dp: jdouble,
    top_dp: jdouble,
    bottom_dp: jdouble,
) -> jdoubleArray {
    let (pt, pb) = catch_unwind(AssertUnwindSafe(|| {
        compute_follow_padding_dp(height_dp, top_dp, bottom_dp)
    }))
    .unwrap_or((top_dp, bottom_dp));

    let Ok(arr) = env.new_double_array(2) else {
        return std::ptr::null_mut();
    };
    let _ = env.set_double_array_region(&arr, 0, &[pt, pb]);
    arr.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeProcessTile3d(
    mut env: JNIEnv,
    _cls: JClass,
    tile_bytes: JByteArray,
    tile_z: jint,
    x: jint,
    y: jint,
    view_zoom: jdouble,
    is_night: jboolean,
    low_detail: jboolean,
    has_turn: jboolean,
    turn_lat: jdouble,
    turn_lon: jdouble,
) -> jstring {
    run_str(&mut env, |env| {
        let bytes = env
            .convert_byte_array(&tile_bytes)
            .map_err(|e| format!("tile bytes: {e}"))?;
        let tier = if low_detail == JNI_TRUE {
            DetailTier::Low
        } else {
            DetailTier::Full
        };
        let turn = if has_turn == JNI_TRUE {
            Some((turn_lat, turn_lon))
        } else {
            None
        };
        let out = process_tile_3d(
            &bytes,
            tile_z.max(0) as u32,
            x.max(0) as u32,
            y.max(0) as u32,
            view_zoom,
            is_night == JNI_TRUE,
            tier,
            turn,
        );
        serde_json::to_string(&out).map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeReplayCreate(
    mut env: JNIEnv,
    _cls: JClass,
    points_json: JString,
) -> jlong {
    let res = catch_unwind(AssertUnwindSafe(|| -> Result<jlong, String> {
        let s = jstr(&mut env, &points_json)?;
        let pts: Vec<TrackPoint> = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        Ok(Box::into_raw(Box::new(ReplayEngine::new(pts))) as jlong)
    }));
    res.ok().and_then(|r| r.ok()).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeReplayFrame(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    active_ms: jlong,
) -> jstring {
    run_str(&mut env, |_| {
        if handle == 0 {
            return Err("null replay handle".to_string());
        }
        let eng = unsafe { &*(handle as *const ReplayEngine) };
        match eng.frame_at_active_ms(active_ms) {
            Some(frame) => serde_json::to_string(&frame).map_err(|e| e.to_string()),
            None => Err("empty replay".to_string()),
        }
    })
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeReplayDestroy(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if handle != 0 {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            drop(Box::from_raw(handle as *mut ReplayEngine));
        }));
    }
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeExportGpx(
    mut env: JNIEnv,
    _cls: JClass,
    trip_name: JString,
    profile: JString,
    points_json: JString,
) -> jstring {
    run_str(&mut env, |env| {
        let name = jstr(env, &trip_name)?;
        let prof = parse_profile(&jstr(env, &profile)?);
        let pts_s = jstr(env, &points_json)?;
        let pts: Vec<TrackPoint> = serde_json::from_str(&pts_s).map_err(|e| e.to_string())?;
        Ok(export_gpx(&name, prof, &pts))
    })
}

#[allow(dead_code)]
fn _keep_jni_false() -> jboolean {
    JNI_FALSE
}

// Display anchors in the offline island layer are not evidence of access.
// Use its bounds, not a broad longitude cutoff that also swallows coastal towns.
fn display_only(lat: f64, lon: f64) -> bool {
    let Ok(g) = global_state().lock() else {
        return true;
    };
    let mut groups = 0;
    for feature in &g.islands {
        if feature.kind != "archipelago" {
            continue;
        }
        let Some([west, south, east, north]) = feature.bounds else {
            return true;
        };
        groups += 1;
        if (west..=east).contains(&lon) && (south..=north).contains(&lat) {
            return true;
        }
    }
    groups < 2
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeDisplayOnly(
    _env: JNIEnv,
    _cls: JClass,
    lat: jdouble,
    lon: jdouble,
) -> jni::sys::jboolean {
    u8::from(display_only(lat, lon))
}

#[no_mangle]
pub extern "system" fn Java_vn_velo_trail_nativebridge_VeloNative_nativeRegional(
    mut env: JNIEnv,
    _cls: JClass,
    profile: JString,
    window: JByteArray,
    lat: jdouble,
    lon: jdouble,
    dest_lat: jdouble,
    dest_lon: jdouble,
    zoom: jdouble,
) -> jstring {
    run_str(&mut env, |env| {
        let mode = match jstr(env, &profile)?.as_str() {
            "walk" => TravelProfile::Walk,
            "bike" => TravelProfile::Bike,
            _ => return Err("profile".into()),
        };
        if display_only(lat, lon) || (zoom <= 0.0 && display_only(dest_lat, dest_lon)) {
            return Err("overview_only".into());
        }
        let n = env.get_array_length(&window).map_err(|_| "window")?;
        if n <= 0 || n as usize > velo_core::regional::MAX_WINDOW {
            return Err("window_size".into());
        }
        let data = env.convert_byte_array(&window).map_err(|_| "window")?;
        if zoom > 0.0 {
            return velo_core::regional::roads(&data, mode, lat, lon, zoom).map_err(str::to_string);
        }
        let result = velo_core::regional::route(&data, mode, (lat, lon), (dest_lat, dest_lon))?;
        let direct = velo_core::geo::haversine_m(lat, lon, dest_lat, dest_lon);
        if result.ok && result.distance_m > (4.0 * direct).max(1000.0) {
            // Extreme detours can indicate missing links (e.g. a river crossing).
            // Keep the geometry inspectable but do not activate guidance.
            let mut preview = serde_json::to_value(result).map_err(|e| e.to_string())?;
            preview["preview_only"] = true.into();
            return Ok(preview.to_string());
        }
        serde_json::to_string(&result).map_err(|e| e.to_string())
    })
}
