use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use velo_core::routing::{
    GraphEdge, GraphNode, RouteMatcher, RoutingGraph, FLAG_BIKE_ALLOWED, FLAG_WALK_ALLOWED,
};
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
fn test_qa_route_graph_contract_astar_and_dijkstra() {
    let path = repo_root().join("Neon").join("qa").join("route-graph.json");
    let raw = std::fs::read_to_string(&path).expect("read Neon/qa/route-graph.json");
    let json: Value = serde_json::from_str(&raw).expect("parse route-graph.json");

    let mut name_to_idx: HashMap<String, u32> = HashMap::new();
    let mut nodes: Vec<GraphNode> = Vec::new();
    let mut add_node = |name: &str| -> u32 {
        if let Some(&idx) = name_to_idx.get(name) {
            return idx;
        }
        let idx = nodes.len() as u32;
        name_to_idx.insert(name.to_string(), idx);
        // Synthetic close nodes so admissible heuristic applies cleanly
        nodes.push(GraphNode {
            lat: 21.0 + (idx as f64) * 0.00001,
            lon: 105.85,
        });
        idx
    };

    let mut edges = Vec::new();
    for e in json["edges"].as_array().unwrap() {
        let arr = e.as_array().unwrap();
        let u = add_node(arr[0].as_str().unwrap());
        let v = add_node(arr[1].as_str().unwrap());
        let meters = arr[2].as_f64().unwrap() as f32;
        let allowed = arr[3].as_array().unwrap();
        let mut flags = 0u16;
        for a in allowed {
            match a.as_str().unwrap() {
                "walk" => flags |= FLAG_WALK_ALLOWED,
                "bike" => flags |= FLAG_BIKE_ALLOWED,
                _ => {}
            }
        }
        edges.push(GraphEdge {
            from: u,
            to: v,
            dist_m: meters,
            flags,
            hw_code: 1,
            name_id: 0,
        });
    }

    let graph = RoutingGraph::from_raw(nodes, edges, vec![String::new()]);
    for c in json["cases"].as_array().unwrap() {
        let arr = c.as_array().unwrap();
        let prof = match arr[0].as_str().unwrap() {
            "walk" => TravelProfile::Walk,
            "bike" => TravelProfile::Bike,
            other => panic!("unknown profile {other}"),
        };
        let s = name_to_idx[arr[1].as_str().unwrap()];
        let t = name_to_idx[arr[2].as_str().unwrap()];
        let expected = arr[3].as_f64();

        let astar = graph.solve_path(prof, s, t, true, true);
        let dijkstra = graph.solve_path(prof, s, t, true, false);
        match expected {
            Some(exp_m) => {
                let (acost, _, _) = astar.expect("A* should find route");
                let (dcost, _, _) = dijkstra.expect("Dijkstra should find route");
                assert!((acost - exp_m).abs() < 1e-3, "A* got {acost}, expected {exp_m}");
                assert!((dcost - exp_m).abs() < 1e-3, "Dijkstra got {dcost}, expected {exp_m}");
            }
            None => {
                assert!(astar.is_none(), "A* must return None for unreachable directed edge");
                assert!(dijkstra.is_none(), "Dijkstra must return None");
            }
        }
    }
}

#[test]
fn test_hanoi_pilot_graph_astar_vs_dijkstra_and_guidance() {
    let gpath = repo_root()
        .join("app")
        .join("src")
        .join("main")
        .join("assets")
        .join("routing")
        .join("hanoi_pilot.velograph");
    let bytes = std::fs::read(&gpath).expect("read hanoi_pilot.velograph");
    let graph = RoutingGraph::from_bytes(&bytes).expect("parse hanoi_pilot.velograph");
    assert!(graph.nodes.len() > 5000);
    assert!(graph.edges.len() > 10000);

    // 1. Verify A* optimality against Dijkstra across 30 node pairs
    let step = graph.nodes.len() / 35;
    for prof in [TravelProfile::Walk, TravelProfile::Bike] {
        for i in 0..15 {
            let u = (i * step) as u32;
            let v = (((i + 7) * step) % graph.nodes.len()) as u32;
            let a = graph.solve_path(prof, u, v, false, true);
            let d = graph.solve_path(prof, u, v, false, false);
            match (a, d) {
                (Some((ac, _, _)), Some((dc, _, _))) => {
                    assert!(
                        (ac - dc).abs() < 1e-4,
                        "A* cost {ac} diverged from Dijkstra {dc} for {prof:?} {u}->{v}"
                    );
                }
                (None, None) => {}
                _ => panic!("A* and Dijkstra reachability mismatch for {u}->{v}"),
            }
        }
    }

    // 2. Real Hoan Kiem -> Nha Hat Lon route (Walk & Bike)
    let walk_res = graph.route_coordinates(
        TravelProfile::Walk,
        21.03155,
        105.8525,
        21.0242,
        105.8576,
    );
    assert!(walk_res.ok, "Walk route failed: {:?}", walk_res.message_vi);
    assert!(walk_res.distance_m > 400.0 && walk_res.distance_m < 3000.0);
    assert!(!walk_res.maneuvers.is_empty());

    let bike_res = graph.route_coordinates(
        TravelProfile::Bike,
        21.03155,
        105.8525,
        21.0242,
        105.8576,
    );
    assert!(bike_res.ok, "Bike route failed: {:?}", bike_res.message_vi);

    // 3. Return to start computes a legal new route (never reverses one-way blindly)
    let ret_bike = graph.route_coordinates(
        TravelProfile::Bike,
        21.0242,
        105.8576,
        21.03155,
        105.8525,
    );
    assert!(ret_bike.ok);

    // 4. Outside pilot coverage explains clearly
    let ooc = graph.route_coordinates(TravelProfile::Walk, 16.0544, 108.2208, 16.0610, 108.2270);
    assert!(!ooc.ok);
    assert_eq!(
        ooc.message_vi.as_deref(),
        Some("Chưa có dữ liệu định tuyến tại đây")
    );

    // 5. RouteMatcher sustained deviation & prompt deduplication
    let mut matcher = RouteMatcher::new(&walk_res);
    let p0 = walk_res.coordinates[0];
    let m1 = matcher.match_fix(1_000, p0[1], p0[0], 4.0, None);
    assert!(m1.on_route);
    assert!(!m1.reroute_needed);
    let _first_prompt = m1.voice_prompt_vi.clone();
    // Repeated fix at exact same spot must not repeat prompt
    let m2 = matcher.match_fix(2_000, p0[1], p0[0], 4.0, None);
    assert!(m2.voice_prompt_vi.is_none());

    // Brief off-route (1 fix) must NOT trigger reroute
    let off1 = matcher.match_fix(5_000, 21.035, 105.865, 5.0, None);
    assert!(!off1.on_route);
    assert!(!off1.reroute_needed);
    // Sustained off-route (>=3 fixes & >=8s) MUST trigger reroute
    let _off2 = matcher.match_fix(9_000, 21.035, 105.865, 5.0, None);
    let off3 = matcher.match_fix(14_000, 21.035, 105.865, 5.0, None);
    assert!(off3.reroute_needed);
}
