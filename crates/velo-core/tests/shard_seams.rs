//! Entirely synthetic geometry. Coordinates are not survey or access data.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use velo_core::{
    geo::haversine_m,
    routing::{
        GraphEdge, GraphNode, RoutingGraph, FLAG_BIKE_ALLOWED as B, FLAG_STEPS as S,
        FLAG_WALK_ALLOWED as W,
    },
    shards::{Corridor, PackError},
    tracking::TravelProfile::{Bike, Walk},
};

const VERSION: u64 = 9001;
const BOTH: u16 = W | B;
// Two roads intersect the same shard boundary. The shorter road has stairs
// and is walk-only, the longer road has a one-way cycling section.
const POINTS: [(u64, i32, i32); 6] = [
    (1, -9000, 0),
    (2, 0, 0),
    (3, 9000, 0),
    (4, -9000, 6000),
    (5, 0, 6000),
    (6, 9000, 6000),
];
// Each tuple is (id, from, to, flags, owner shard). No generated reverse.
const LINKS: [(u64, u64, u64, u16, u32); 14] = [
    (11, 1, 2, W | S, 1),
    (12, 2, 1, W | S, 1),
    (13, 2, 3, W, 2),
    (14, 3, 2, W, 2),
    (21, 1, 4, BOTH, 1),
    (22, 4, 1, BOTH, 1),
    (23, 4, 5, BOTH, 1),
    (24, 5, 4, BOTH, 1),
    (25, 5, 6, BOTH, 2),
    (26, 6, 5, W, 2),
    (27, 6, 3, BOTH, 2),
    (28, 3, 6, BOTH, 2),
    (31, 2, 5, W, 1),
    (32, 5, 2, W, 1),
];

fn payload(id: u32) -> Value {
    let (west, east) = if id == 1 { (-12000, 0) } else { (0, 12000) };
    let ns: Vec<_> = POINTS
        .iter()
        .filter(|(_, x, _)| (west..=east).contains(x))
        .map(|(i, x, y)| json!({"id":i,"lon_e7":x,"lat_e7":y}))
        .collect();
    let es: Vec<_> = LINKS
        .iter()
        .filter(|e| e.4 == id)
        .map(|(i, a, b, flags, _)| json!({"id":i,"from":a,"to":b,"flags":flags,"hw_code":1}))
        .collect();
    json!({"schema":1,"snapshot":VERSION,"id":id,"neighbor":3-id,"profiles":BOTH,
        "bounds":{"west":west,"east":east,"south":-1000,"north":8000},"nodes":ns,"edges":es})
}

fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

fn catalog(a: &Value, b: &Value, portals: &[u64]) -> Value {
    let entry = |p: &Value| {
        let raw = bytes(p);
        json!({"id":p["id"],"neighbor":p["neighbor"],"bounds":p["bounds"],"profiles":p["profiles"],
            "bytes":raw.len(),"sha256":format!("{:x}",Sha256::digest(&raw))})
    };
    json!({"schema":1,"snapshot":VERSION,"semantics":"directed-edge-v1",
        "shards":[entry(a),entry(b)],"portals":portals})
}

fn load(c: &Value, a: &Value, b: &Value) -> Result<Corridor, PackError> {
    let left = bytes(a);
    let right = bytes(b);
    Corridor::open(&bytes(c), VERSION, |id| match id {
        1 => Some(&left),
        2 => Some(&right),
        _ => None,
    })
}

fn open(a: &Value, b: &Value) -> Result<Corridor, PackError> {
    load(&catalog(a, b, &[2, 5]), a, b)
}

fn unsplit() -> RoutingGraph {
    let ns: Vec<_> = POINTS
        .iter()
        .map(|(_, x, y)| GraphNode {
            lat: f64::from(*y) / 1e7,
            lon: f64::from(*x) / 1e7,
        })
        .collect();
    let es = LINKS
        .iter()
        .map(|&(_, a, b, flags, _)| {
            let u = ns[a as usize - 1];
            let v = ns[b as usize - 1];
            GraphEdge {
                from: a as u32 - 1,
                to: b as u32 - 1,
                flags,
                hw_code: 1,
                name_id: 0,
                dist_m: haversine_m(u.lat, u.lon, v.lat, v.lon) as f32,
            }
        })
        .collect();
    RoutingGraph::from_raw(ns, es, vec![String::new()])
}

#[test]
fn split_astar_matches_unsplit_dijkstra_for_all_sixty_ordered_queries() {
    let g = unsplit();
    let a = payload(1);
    let b = payload(2);
    let pair = open(&a, &b).unwrap();
    let reordered = load(&catalog(&b, &a, &[2, 5]), &a, &b).unwrap();
    for p in [Walk, Bike] {
        for from in 1..=6 {
            for to in 1..=6 {
                if from == to {
                    continue;
                }
                let expected = g.solve_path(p, from - 1, to - 1, false, false);
                for candidate in [&pair, &reordered] {
                    let result = candidate.route(p, from.into(), to.into());
                    match expected.as_ref() {
                        None => assert_eq!(result.unwrap_err(), PackError::Unreachable),
                        Some((cost, _, _)) => {
                            let path = result.unwrap();
                            assert!((path.profile_cost - cost).abs() < 0.001);
                            assert_eq!(path.node_ids.len(), path.edge_ids.len() + 1);
                            assert_eq!(path.snapshot, VERSION);
                            let mut meters = 0.0;
                            for (step, id) in path.node_ids.windows(2).zip(&path.edge_ids) {
                                let i = LINKS.iter().position(|link| link.0 == *id).unwrap();
                                assert_eq!(step, [LINKS[i].1, LINKS[i].2]);
                                assert!(RoutingGraph::edge_allowed(&g.edges[i], p));
                                meters += f64::from(g.edges[i].dist_m);
                            }
                            assert!((path.meters - meters).abs() < 0.001);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn direction_stairs_and_previous_edge_survive_the_seam() {
    let p = open(&payload(1), &payload(2)).unwrap();
    assert_eq!(p.route(Walk, 1, 3).unwrap().edge_ids, vec![11, 13]);
    assert_eq!(p.route(Walk, 3, 1).unwrap().edge_ids, vec![14, 12]);
    let ride = p.route(Bike, 1, 3).unwrap();
    assert_eq!(ride.node_ids, vec![1, 4, 5, 6, 3]);
    assert_eq!(ride.edge_ids, vec![21, 23, 25, 27]);
    assert_eq!(p.route(Bike, 3, 1).unwrap_err(), PackError::Unreachable);
    assert_eq!(p.route(Walk, 1, 1).unwrap_err(), PackError::SameAnchor);
    assert_eq!(
        p.route(Bike, 44, 3).unwrap_err(),
        PackError::UnknownAnchor(44)
    );
}

#[test]
fn two_coasts_have_no_implied_bridge_even_when_endpoints_coincide() {
    let a = payload(1);
    let mut b = payload(2);
    // Different stable IDs at the exact same coordinates. Matching E7
    // values alone are not evidence for a bridge, junction or ferry.
    for n in b["nodes"].as_array_mut().unwrap() {
        if let Some(2 | 5) = n["id"].as_u64() {
            n["id"] = json!(n["id"].as_u64().unwrap() + 100);
        }
    }
    for e in b["edges"].as_array_mut().unwrap() {
        for key in ["from", "to"] {
            if let Some(2 | 5) = e[key].as_u64() {
                e[key] = json!(e[key].as_u64().unwrap() + 100);
            }
        }
    }
    let pair = load(&catalog(&a, &b, &[]), &a, &b).unwrap();
    for p in [Walk, Bike] {
        assert_eq!(pair.route(p, 1, 3).unwrap_err(), PackError::Unreachable);
        assert_eq!(pair.route(p, 3, 1).unwrap_err(), PackError::Unreachable);
    }
    assert_eq!(open(&a, &b).err(), Some(PackError::PortalMismatch));
}

#[test]
fn missing_neighbor_mix_and_tampering_are_rejected() {
    let a = payload(1);
    let mut b = payload(2);
    let c = catalog(&a, &b, &[2, 5]);
    let left = bytes(&a);
    assert_eq!(
        Corridor::open(&bytes(&c), VERSION, |id| (id == 1)
            .then_some(left.as_slice()))
        .err(),
        Some(PackError::Missing(2))
    );
    assert_eq!(
        Corridor::open(&bytes(&c), VERSION + 1, |_| panic!(
            "read before compatibility check"
        ))
        .err(),
        Some(PackError::IncompatibleVersion)
    );
    b["snapshot"] = json!(VERSION + 1);
    assert_eq!(load(&c, &a, &b).err(), Some(PackError::Integrity(2)));
    assert_eq!(open(&a, &b).err(), Some(PackError::IncompatibleVersion));
    b["snapshot"] = json!(VERSION);
    b["neighbor"] = json!(3);
    assert_eq!(open(&a, &b).err(), Some(PackError::WrongNeighbor));
    let mut invalid = c.clone();
    invalid["shards"][1]["bytes"] = json!(524289);
    assert_eq!(
        Corridor::open(&bytes(&invalid), VERSION, |_| panic!("oversize read")).err(),
        Some(PackError::Limit)
    );
    invalid = c;
    invalid["semantics"] = json!("via-way-v2");
    assert_eq!(
        load(&invalid, &a, &b).err(),
        Some(PackError::IncompatibleVersion)
    );
}

#[test]
fn exact_portal_identity_coverage_and_local_ownership_are_required() {
    let a = payload(1);
    let mut b = payload(2);
    b["nodes"][0]["lat_e7"] = json!(1);
    assert_eq!(open(&a, &b).err(), Some(PackError::PortalMismatch));
    b = payload(2);
    b["nodes"][1]["lon_e7"] = json!(15000);
    assert_eq!(open(&a, &b).err(), Some(PackError::Coverage));
    b = payload(2);
    b["bounds"]["west"] = json!(-100);
    assert_eq!(open(&a, &b).err(), Some(PackError::Coverage));
    b = payload(2);
    b["edges"][0]["to"] = json!(1);
    assert_eq!(open(&a, &b).err(), Some(PackError::InvalidTopology));
    b = payload(2);
    b["edges"][0]["id"] = json!(11);
    assert_eq!(open(&a, &b).err(), Some(PackError::InvalidTopology));
    b = payload(2);
    assert_eq!(
        load(&catalog(&a, &b, &[2]), &a, &b).err(),
        Some(PackError::PortalMismatch)
    );
    b["turn_restrictions"] = json!([{"from":23,"to":25}]);
    assert_eq!(open(&a, &b).err(), Some(PackError::Malformed));
}

#[test]
fn profile_not_installed_is_not_a_missing_road() {
    let a = payload(1);
    let mut b = payload(2);
    b["profiles"] = json!(W);
    for edge in b["edges"].as_array_mut().unwrap() {
        edge["flags"] = json!(W);
    }
    let pair = open(&a, &b).unwrap();
    assert!(pair.route(Walk, 1, 3).is_ok());
    assert_eq!(
        pair.route(Bike, 1, 3).unwrap_err(),
        PackError::ProfileUnavailable
    );
}
