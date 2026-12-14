//! Local replay for the audited OSM fixture; not a downloader or a phone route service.
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::Path,
};
use velo_core::{
    geo::haversine_m,
    routing::{GraphEdge, GraphNode, RoutingGraph},
    shards::{Corridor, PackError},
    tracking::TravelProfile::{Bike, Walk},
};

#[derive(Deserialize)]
struct Node {
    id: u64,
    lat_e7: i32,
    lon_e7: i32,
}
#[derive(Deserialize)]
struct Edge {
    id: u64,
    from: u64,
    to: u64,
    flags: u16,
    hw_code: u8,
    way: u64,
    segment: usize,
    reverse: bool,
}
#[derive(Deserialize)]
struct Witness {
    name: String,
    from: u64,
    to: u64,
    walk: bool,
    bike: bool,
}
#[derive(Deserialize)]
struct Fixture {
    snapshot: u64,
    split_e7: i32,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    source_ways: BTreeMap<u64, Vec<u64>>,
    forbidden: Vec<u64>,
    anchors: Vec<u64>,
    witnesses: Vec<Witness>,
}

fn run(dir: &Path) -> serde_json::Value {
    let read = |f: &str| fs::read(dir.join(f)).unwrap();
    let r: Fixture = serde_json::from_slice(&read("reference.json")).unwrap();
    assert!(r.anchors.len() >= 4 && r.anchors.len() <= 64);
    let mut index = BTreeMap::new();
    let mut coords = vec![];
    for n in &r.nodes {
        assert!(index.insert(n.id, coords.len() as u32).is_none());
        coords.push(GraphNode {
            lat: f64::from(n.lat_e7) / 1e7,
            lon: f64::from(n.lon_e7) / 1e7,
        });
    }
    let prohibited: BTreeSet<_> = r.forbidden.iter().copied().collect();
    let mut links = vec![];
    let mut edge_ids = BTreeMap::new();
    for edge in &r.edges {
        assert!(!prohibited.contains(&edge.way));
        let refs = &r.source_ways[&edge.way];
        let mut original = [refs[edge.segment], refs[edge.segment + 1]];
        if edge.reverse {
            original.reverse();
        }
        assert_eq!(
            original,
            [edge.from, edge.to],
            "not consecutive OSM node references"
        );
        assert_eq!(
            edge.id,
            (edge.way << 21) | (((edge.segment as u64) + 1) << 1) | u64::from(edge.reverse)
        );
        let from = index[&edge.from];
        let to = index[&edge.to];
        let u = coords[from as usize];
        let v = coords[to as usize];
        let d = haversine_m(u.lat, u.lon, v.lat, v.lon);
        assert!(edge_ids.insert(edge.id, links.len()).is_none());
        links.push(GraphEdge {
            from,
            to,
            dist_m: d as f32,
            flags: edge.flags,
            hw_code: edge.hw_code,
            name_id: 0,
        });
    }
    let original = RoutingGraph::from_raw(coords, links, vec![String::new()]);
    let manifest = read("manifest.json");
    let left = read("west.json");
    let right = read("east.json");
    let get = |id| match id {
        1 => Some(left.as_slice()),
        2 => Some(right.as_slice()),
        _ => None,
    };
    assert_eq!(
        Corridor::open(&manifest, r.snapshot, |id| if id == 2 {
            None
        } else {
            get(id)
        })
        .err(),
        Some(PackError::Missing(2))
    );
    assert_eq!(
        Corridor::open(&manifest, r.snapshot + 1, get).err(),
        Some(PackError::IncompatibleVersion)
    );
    let mut swapped: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    swapped["shards"].as_array_mut().unwrap().reverse();
    let ready = Corridor::open(&manifest, r.snapshot, get).unwrap();
    let reverse_order =
        Corridor::open(&serde_json::to_vec(&swapped).unwrap(), r.snapshot, get).unwrap();
    let mut summary = vec![];
    let is_cross = |a: u64, b: u64| {
        let x = r.nodes[index[&a] as usize].lon_e7;
        let y = r.nodes[index[&b] as usize].lon_e7;
        x.min(y) < r.split_e7 && x.max(y) > r.split_e7
    };
    for profile in [Walk, Bike] {
        let (mut queries, mut reachable, mut cross, mut cross_ok, mut cross_reverse) =
            (0, 0, 0, 0, 0);
        for &a in &r.anchors {
            for &b in &r.anchors {
                if a == b {
                    continue;
                }
                queries += 1;
                let expected = original.solve_path(profile, index[&a], index[&b], false, false);
                if expected.is_some() {
                    reachable += 1;
                }
                if is_cross(a, b) {
                    cross += 1;
                    if expected.is_some() {
                        cross_ok += 1;
                        if r.nodes[index[&a] as usize].lon_e7 > r.split_e7 {
                            cross_reverse += 1;
                        }
                    }
                }
                for pair in [&ready, &reverse_order] {
                    let path = pair.route(profile, a, b);
                    if let Some((optimal, _, _)) = expected.as_ref() {
                        let path = path.unwrap();
                        assert_eq!(path.node_ids.first(), Some(&a));
                        assert_eq!(path.node_ids.last(), Some(&b));
                        assert_eq!(path.edge_ids.len() + 1, path.node_ids.len());
                        assert!(
                            (path.profile_cost - *optimal).abs() < 0.001,
                            "{:?}: {a} to {b}",
                            profile
                        );
                        let mut total = 0.;
                        for (uv, e) in path.node_ids.windows(2).zip(&path.edge_ids) {
                            let i = edge_ids[e];
                            let ed = &original.edges[i];
                            assert!(RoutingGraph::edge_allowed(ed, profile));
                            assert_eq!([r.edges[i].from, r.edges[i].to], uv);
                            total += f64::from(ed.dist_m);
                        }
                        assert!((total - path.meters).abs() < 0.001);
                    } else {
                        assert_eq!(path.unwrap_err(), PackError::Unreachable);
                    }
                }
            }
        }
        assert!(cross_ok > 0, "No verified crossing for {:?}", profile);
        summary.push(json!({"mode":profile.as_str(),"ordered_pairs":queries,"reachable":reachable,"unreachable":queries-reachable,
            "cross_pairs":cross,"west_to_east_ok":cross_ok-cross_reverse,"east_to_west_ok":cross_reverse}));
    }
    // Counterfactual closure test using only existing OSM objects. Do
    // not add any new nodes, ferries or edges. Both real bridge ways
    // crossing the local mapped water polygon are removed together.
    let bridges = [469364050, 609967146];
    let mut closed: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    let mut packs = vec![];
    for (id, data) in [left.as_slice(), right.as_slice()].into_iter().enumerate() {
        use sha2::{Digest, Sha256};
        let mut p: serde_json::Value = serde_json::from_slice(data).unwrap();
        p["edges"].as_array_mut().unwrap().retain(|edge| {
            let source = r.edges[edge_ids[&edge["id"].as_u64().unwrap()]].way;
            !bridges.contains(&source)
        });
        let bytes = serde_json::to_vec(&p).unwrap();
        closed["shards"][id]["sha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
        closed["shards"][id]["bytes"] = json!(bytes.len());
        packs.push(bytes);
    }
    let closed = Corridor::open(&serde_json::to_vec(&closed).unwrap(), r.snapshot, |i| {
        Some(&packs[i as usize - 1])
    })
    .unwrap();
    for p in [Walk, Bike] {
        for (a, b) in [(4636963244, 383595862), (383595862, 4636963244)] {
            let path = ready.route(p, a, b).unwrap();
            assert!(path.node_ids.contains(&5757778743));
            assert!(path
                .edge_ids
                .iter()
                .all(|id| r.edges[edge_ids[id]].way == 469364050));
            assert_eq!(closed.route(p, a, b).unwrap_err(), PackError::Unreachable);
        }
    }
    for wid in [
        35113525, 1125163242, 1366273358, 604803382, 1264683487, 1267814249, 599650680, 1267814252,
    ] {
        assert!(prohibited.contains(&wid), "Unreviewed way {wid}");
    }
    assert_eq!(
        ready.route(Bike, 1769496222, 1894611487).unwrap_err(),
        PackError::Unreachable
    );
    assert_eq!(
        ready.route(Bike, 1894611487, 1769496222).unwrap().node_ids,
        vec![1894611487, 1769496222]
    );

    let mut proofs = vec![];
    for w in &r.witnesses {
        let walk = ready.route(Walk, w.from, w.to);
        let bike = ready.route(Bike, w.from, w.to);
        assert_eq!(
            (walk.is_ok(), bike.is_ok()),
            (w.walk, w.bike),
            "unexpected: {}",
            w.name
        );
        proofs.push(json!({"name":w.name,"from":w.from,"to":w.to,
            "walk_m":walk.ok().map(|v|v.meters),"bike_m":bike.ok().map(|v|v.meters)}));
    }
    json!({"snapshot":r.snapshot,"catalog_orders":2,"modes":summary,"witnesses":proofs,
        "nodes":r.nodes.len(),"directed_edges":r.edges.len(),"anchors":r.anchors.len(),
        "portal_count":swapped["portals"].as_array().unwrap().len(),
        "two_bridge_removal_unreachable":true,"excluded_restrictions_verified":true,
        "missing_neighbor_rejected":true,"wrong_version_rejected":true})
}

fn main() {
    let path = env::args_os().nth(1).expect("provide fixture directory");
    println!(
        "{}",
        serde_json::to_string_pretty(&run(Path::new(&path))).unwrap()
    );
}
