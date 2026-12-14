//! Independent expanded-state Dijkstra over a small synthetic graph, plus
//! two pinned OSM movements. The latter are not routes through whole streets.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use velo_core::{
    geo::haversine_m,
    routing::{FLAG_BIKE_ALLOWED as B, FLAG_STEPS as S, FLAG_WALK_ALLOWED as W},
    shards::{Corridor, PackError},
    tracking::TravelProfile::{self, Bike, Walk},
};

const BOTH: u16 = W | B;
const N: [(i32, i32); 6] = [
    (-9000, 0),
    (0, 0),
    (9000, 0),
    (-6000, 5000),
    (7000, 7000),
    (11000, -5000),
];
// (persistent edge ID, from, to, flags, owner). Edge 11 is the quickest
// approach to the portal but not always the best approach to the destination.
const E: [(u64, u64, u64, u16, u64); 10] = [
    (11, 1, 2, BOTH, 1),
    (12, 1, 4, BOTH, 1),
    (13, 4, 2, BOTH, 1),
    (14, 2, 1, W, 1),
    (21, 2, 3, BOTH, 2),
    (22, 2, 5, BOTH, 2),
    (23, 3, 2, BOTH, 2),
    (24, 5, 2, BOTH, 2),
    (25, 2, 6, W | S, 2),
    (26, 6, 5, W, 2),
];

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn synthetic() -> Value {
    let mut payloads = vec![];
    for i in 1..=2 {
        let (west, east) = if i == 1 { (-12000, 0) } else { (0, 12000) };
        let ns: Vec<_> = N
            .iter()
            .enumerate()
            .filter(|(_, n)| (west..=east).contains(&n.0))
            .map(|(id, (x, y))| json!({"id":id+1,"lon_e7":x,"lat_e7":y}))
            .collect();
        let es: Vec<_> = E
            .iter()
            .filter(|e| e.4 == i)
            .map(|(id, a, b, flags, _)| json!({"id":id,"from":a,"to":b,"flags":flags,"hw_code":1}))
            .collect();
        payloads.push(json!({"schema":2,"id":i,"neighbor":3-i,"snapshot":42,"profiles":BOTH,"nodes":ns,"edges":es,
            "bounds":{"west":west,"east":east,"south":-6000,"north":8000}}));
    }
    let mut x = json!({"manifest":{"schema":2,"semantics":"directed-via-node-v2","snapshot":42,"portals":[2],
        "turns":[
            {"relation_id":1,"from_edge":11,"via_node":2,"to_edge":21,"tags":{"type":"restriction","restriction":"no_straight_on"}},
            {"relation_id":2,"from_edge":11,"via_node":2,"to_edge":21,"tags":{"type":"restriction","restriction:foot":"only_straight_on"}},
            {"relation_id":3,"from_edge":13,"via_node":2,"to_edge":21,"tags":{"type":"restriction","restriction:bicycle":"only_left_turn"}},
            {"relation_id":4,"from_edge":23,"via_node":2,"to_edge":14,"tags":{"type":"restriction","restriction:foot":"no_straight_on"}},
            {"relation_id":5,"from_edge":24,"via_node":2,"to_edge":21,"tags":{"type":"restriction","restriction":"no_left_turn","except":"bicycle;psv"}}
        ]},"payloads":payloads});
    rehash(&mut x);
    x
}

fn rehash(x: &mut Value) {
    let entries:Vec<_>=x["payloads"].as_array().unwrap().iter().map(|p|{
        let raw=encode(p);
        json!({"id":p["id"],"neighbor":p["neighbor"],"bounds":p["bounds"],"profiles":p["profiles"],
            "bytes":raw.len(),"sha256":format!("{:x}",Sha256::digest(&raw))})
    }).collect();
    x["manifest"]["shards"] = json!(entries);
}

fn open(x: &Value) -> Result<Corridor, PackError> {
    let m = &x["manifest"];
    let (a, b) = (encode(&x["payloads"][0]), encode(&x["payloads"][1]));
    Corridor::open_turns(&encode(m), m["snapshot"].as_u64().unwrap(), |id| match id {
        1 => Some(&a),
        2 => Some(&b),
        _ => None,
    })
}

fn allowed(p: TravelProfile, flags: u16) -> bool {
    match p {
        Walk => flags & W != 0,
        Bike => flags & B != 0 && flags & S == 0,
    }
}
fn valid(p: TravelProfile, prior: u64, next: u64) -> bool {
    match (p, prior) {
        (Bike, 11) => next != 21,
        (Walk, 11) | (Bike, 13) => next == 21,
        (Walk, 23) => next != 14,
        _ => true,
    }
}
// Independent linear scan: different state ordering, no production
// adjacency, restriction parsing or heap. Fixture has neutral edge weights.
type OracleEdge = (u64, u64, u64, u16, u64);
fn dijkstra(
    edges: &[OracleEdge],
    p: TravelProfile,
    start: u64,
    end: u64,
    prior: u64,
    valid: impl Fn(TravelProfile, u64, u64) -> bool,
    cost: impl Fn(u64, u64) -> f64,
) -> Option<f64> {
    let mut best = vec![f64::INFINITY; edges.len() + 1];
    let mut done = vec![false; edges.len() + 1];
    best[edges.len()] = 0.;
    loop {
        let idx = (0..best.len())
            .filter(|&i| !done[i] && best[i].is_finite())
            .min_by(|&i, &j| best[i].total_cmp(&best[j]))?;
        let (u, last) = if idx == edges.len() {
            (start, prior)
        } else {
            (edges[idx].2, edges[idx].0)
        };
        if u == end {
            return Some(best[idx]);
        }
        done[idx] = true;
        for (i, &(eid, from, to, flags, _)) in edges.iter().enumerate() {
            if from != u || !allowed(p, flags) || !valid(p, last, eid) {
                continue;
            }
            best[i] = best[i].min(best[idx] + cost(from, to));
        }
    }
}

#[test]
fn all_starts_and_resumed_legs_match_independent_dijkstra_in_both_orders() {
    let mut x = synthetic();
    let normal = open(&x).unwrap();
    for p in x["payloads"].as_array_mut().unwrap() {
        p["edges"].as_array_mut().unwrap().reverse();
    }
    rehash(&mut x);
    for key in ["shards", "turns"] {
        x["manifest"][key].as_array_mut().unwrap().reverse();
    }
    let reversed = open(&x).unwrap();
    let mut n = 0;
    for p in [Walk, Bike] {
        for a in 1..=6 {
            let priors = E
                .iter()
                .filter(|e| e.2 == a && allowed(p, e.3))
                .map(|e| e.0);
            for incoming in std::iter::once(0).chain(priors) {
                for b in 1..=6 {
                    if a == b {
                        continue;
                    }
                    n += 1;
                    let expected = dijkstra(&E, p, a, b, incoming, valid, |from, to| {
                        let xy = |n: u64| {
                            let (x, y) = N[(n - 1) as usize];
                            (f64::from(y) / 1e7, f64::from(x) / 1e7)
                        };
                        let (a, b) = xy(from);
                        let (c, d) = xy(to);
                        f64::from(haversine_m(a, b, c, d) as f32)
                    });
                    let run = |c: &Corridor| {
                        if incoming == 0 {
                            c.route(p, a, b)
                        } else {
                            c.route_after(p, a, b, incoming)
                        }
                    };
                    let first = run(&normal);
                    let second = run(&reversed);
                    if let Some(cost) = expected {
                        let path = first.unwrap();
                        assert_eq!(path.edge_ids, second.unwrap().edge_ids);
                        assert_eq!(path.node_ids.first(), Some(&a));
                        assert_eq!(path.node_ids.last(), Some(&b));
                        assert_eq!(path.node_ids.len(), path.edge_ids.len() + 1);
                        assert!((path.profile_cost - cost).abs() < 1e-6);
                        let mut last = incoming;
                        for (pair, id) in path.node_ids.windows(2).zip(path.edge_ids) {
                            let e = E.iter().find(|e| e.0 == id).unwrap();
                            assert_eq!(pair, [e.1, e.2]);
                            assert!(allowed(p, e.3) && valid(p, last, id));
                            last = id;
                        }
                    } else {
                        for actual in [first, second] {
                            assert_eq!(actual.unwrap_err(), PackError::Unreachable);
                        }
                    }
                }
            }
        }
    }
    assert_eq!(n, 145);
}

#[test]
fn alternative_approach_and_parallel_edges_must_not_be_merged() {
    let mut x = synthetic();
    let c = open(&x).unwrap();
    assert_eq!(c.route(Bike, 1, 3).unwrap().edge_ids, [12, 13, 21]);
    assert_eq!(c.route(Walk, 1, 3).unwrap().edge_ids, [11, 21]);
    assert_eq!(c.route(Bike, 1, 5).unwrap().edge_ids, [11, 22]);
    assert_eq!(c.route(Walk, 1, 5).unwrap().edge_ids, [12, 13, 22]);
    assert_eq!(c.route_after(Bike, 2, 3, 13).unwrap().edge_ids, [21]);
    for id in [0, 999, 21, 14] {
        assert_eq!(
            c.route_after(Bike, 2, 3, id).unwrap_err(),
            PackError::InvalidIncoming
        );
    }
    assert_eq!(
        c.route_after(Bike, 6, 5, 25).unwrap_err(),
        PackError::InvalidIncoming
    );
    let mut extra = x["payloads"][0]["edges"][0].clone();
    extra["id"] = json!(15);
    x["payloads"][0]["edges"]
        .as_array_mut()
        .unwrap()
        .push(extra);
    rehash(&mut x);
    assert_eq!(
        open(&x).unwrap().route(Bike, 1, 3).unwrap().edge_ids,
        [15, 21]
    );
}

#[test]
fn unsupported_incomplete_conflicting_or_conditional_data_fails_closed() {
    let x = synthetic();
    for tags in [
        json!({"type":"restriction","restriction:conditional":"no_left_turn @ (07:00-09:00)"}),
        json!({"type":"restriction","restriction":"no_right_turn","restriction:bicycle:conditional":"none @ (Mo)"}),
        json!({"type":"restriction","restriction":"no_left_turn","except":"bicyle"}),
        json!({"type":"restriction","restriction":"no_exit"}),
        json!({"type":"restriction","restriction":"no_u_turn"}),
        json!({"type":"restriction","restriction:bicycle":"only_straight_on","except":"bicycle"}),
        json!({"type":"restriction","restriction":"no_right_turn","restriction:foot":null}),
        json!({"type":"restriction","restriction":"no_left_turn","restriction:bicycle":"only_right_turn"}),
    ] {
        let mut q = x.clone();
        q["manifest"]["turns"][0]["tags"] = tags;
        assert!(open(&q).is_err());
    }
    for (key, bad) in [
        ("via_way", json!(24)),
        ("via_node", json!(3)),
        ("relation_id", json!(2)),
        ("from_edge", json!(999)),
        ("to_edge", json!(12)),
        ("to_edge", json!(14)),
    ] {
        let mut q = x.clone();
        q["manifest"]["turns"][0][key] = bad;
        assert!(open(&q).is_err());
    }
    for value in [json!(null), json!([])] {
        let mut q = x.clone();
        q["manifest"]["turns"] = value;
        assert!(open(&q).is_err());
    }
    let mut q = x.clone();
    q["manifest"]["turns"][2]["from_edge"] = json!(11);
    assert_eq!(open(&q).err(), Some(PackError::InvalidTurn));
    q["manifest"].as_object_mut().unwrap().remove("turns");
    assert!(open(&q).is_err());
    q["manifest"]["schema"] = json!(1);
    q["manifest"]["semantics"] = json!("directed-edge-v1");
    assert_eq!(open(&q).err(), Some(PackError::IncompatibleVersion));
    assert_eq!(
        Corridor::open(&encode(&x["manifest"]), 42, |_| None).err(),
        Some(PackError::IncompatibleVersion)
    );
    q = x.clone();
    q["payloads"][0]["schema"] = json!(1);
    rehash(&mut q);
    assert_eq!(open(&q).err(), Some(PackError::IncompatibleVersion));
    q = x.clone();
    q["payloads"][1]["edges"][0]["flags"] = json!(W);
    assert_eq!(open(&q).err(), Some(PackError::Integrity(2)));
    let a = encode(&x["payloads"][0]);
    assert_eq!(
        Corridor::open_turns(&encode(&x["manifest"]), 42, |id| (id == 1)
            .then_some(a.as_slice()))
        .err(),
        Some(PackError::Missing(2))
    );
}

#[test]
fn saigon_via_nodes_respect_bicycle_exception_fresh_start_and_resumption() {
    for (raw, r, a, v, b, exempt) in [
        (
            include_str!("fixtures/via-node/15625116.json"),
            15625116_u64,
            12997185877_u64,
            411919798_u64,
            11945620237_u64,
            false,
        ),
        (
            include_str!("fixtures/via-node/15920862.json"),
            15920862,
            411925996,
            411926524,
            13513781586,
            true,
        ),
    ] {
        let mut x: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(x["manifest"]["turns"][0]["relation_id"], r);
        assert_eq!(x["manifest"]["snapshot"], 20261212000000_u64);
        for _ in 0..2 {
            let c = open(&x).unwrap();
            for mode in [Walk, Bike] {
                // Oracle uses source topology and E7 coordinates directly,
                // not manifest flags, IDs, adjacency or production costs.
                let coords = |id: u64| {
                    let node = x["payloads"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .flat_map(|shard| shard["nodes"].as_array().unwrap())
                        .find(|n| n["id"] == id)
                        .unwrap();
                    (
                        node["lat_e7"].as_f64().unwrap() / 1e7,
                        node["lon_e7"].as_f64().unwrap() / 1e7,
                    )
                };
                let uncut = [
                    (1, a, v, BOTH, 0),
                    (2, v, a, W, 0),
                    (3, v, b, BOTH, 0),
                    (4, b, v, BOTH, 0),
                ];
                for from in [a, v, b] {
                    for to in [a, v, b] {
                        if from == to {
                            continue;
                        }
                        let expected = dijkstra(
                            &uncut,
                            mode,
                            from,
                            to,
                            0,
                            |p, last, next| !(p == Bike && !exempt && last == 1 && next == 3),
                            |u, w| {
                                let (y1, x1) = coords(u);
                                let (y2, x2) = coords(w);
                                // Hòa Mỹ is the one residential way.
                                let mult = if mode == Bike && r == 15920862 && (u == b || w == b) {
                                    0.94
                                } else {
                                    1.
                                };
                                f64::from(haversine_m(y1, x1, y2, x2) as f32) * mult
                            },
                        );
                        let actual = c.route(mode, from, to);
                        match expected {
                            Some(cost) => {
                                assert!((actual.unwrap().profile_cost - cost).abs() < 1e-6)
                            }
                            None => assert_eq!(actual.unwrap_err(), PackError::Unreachable),
                        }
                    }
                }
                let approach = c.route(mode, a, v).unwrap();
                let exit = c.route(mode, v, b).unwrap();
                let path = c.route(mode, a, b);
                let leg = c.route_after(mode, v, b, approach.edge_ids[0]);
                if mode == Bike && !exempt {
                    assert_eq!(path.unwrap_err(), PackError::Unreachable);
                    assert_eq!(leg.unwrap_err(), PackError::Unreachable);
                } else {
                    let path = path.unwrap();
                    assert_eq!(path.node_ids, [a, v, b]);
                    assert_eq!(leg.unwrap().edge_ids, exit.edge_ids);
                    assert!((path.meters - approach.meters - exit.meters).abs() < 1e-6);
                }
            }
            // Both approaches are oneway=yes for bikes, not for walkers.
            assert_eq!(c.route(Bike, b, a).unwrap_err(), PackError::Unreachable);
            assert_eq!(c.route(Walk, b, a).unwrap().node_ids, [b, v, a]);
            x["manifest"]["shards"].as_array_mut().unwrap().reverse();
        }
    }
}
