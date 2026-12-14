use velo_core::geo::haversine_m;
use velo_core::gpx::export_gpx;
use velo_core::routing::{
    GraphEdge, GraphNode, Maneuver, RouteMatcher, RouteResult, RoutingGraph, FLAG_BIKE_ALLOWED,
    FLAG_CROSSING, FLAG_WALK_ALLOWED,
};
use velo_core::tracking::{
    GpsFix, TrackingConfig, TrackingEngine, TravelProfile,
    TravelProfile::{Bike, Walk},
};

fn pilot() -> RoutingGraph {
    RoutingGraph::from_bytes(include_bytes!(
        "../../../app/src/main/assets/routing/hanoi_pilot.velograph"
    ))
    .unwrap()
}

fn street(with_return: bool) -> RoutingGraph {
    let nodes = vec![
        GraphNode {
            lat: 21.03,
            lon: 105.85,
        },
        GraphNode {
            lat: 21.03,
            lon: 105.853,
        },
        GraphNode {
            lat: 21.032,
            lon: 105.853,
        },
    ];
    let edge = |from, to, flags, dist_m| GraphEdge {
        from,
        to,
        flags,
        dist_m,
        hw_code: 1,
        name_id: 0,
    };
    let mut edges = vec![
        edge(0, 1, FLAG_WALK_ALLOWED | FLAG_BIKE_ALLOWED, 312.),
        edge(1, 0, FLAG_WALK_ALLOWED, 312.),
        edge(1, 2, FLAG_WALK_ALLOWED | FLAG_BIKE_ALLOWED, 222.),
    ];
    if with_return {
        edges.push(edge(2, 0, FLAG_BIKE_ALLOWED, 383.));
    }
    RoutingGraph::from_raw(nodes, edges, vec!["Phố thử".into()])
}

#[test]
fn same_edge_forward_partial_and_reverse_require_legal_directions() {
    let g = street(false);
    for profile in [Walk, Bike] {
        let route = g.route_coordinates(profile, 21.03001, 105.8506, 21.02999, 105.8512);
        assert!(route.ok, "{:?}", route.message_vi);
        assert_eq!(route.coordinates.len(), 2);
        assert!((route.distance_m - 62.4).abs() < 0.1);
        assert!((route.coordinates[0][0] - 105.8506).abs() < 1e-7);
        assert!((route.coordinates[1][0] - 105.8512).abs() < 1e-7);
        assert!((route.maneuvers[0].distance_m - 62.4).abs() < 0.1);
        assert!(
            !g.route_coordinates(profile, 21.03, 105.8506, 21.03, 105.8506)
                .ok
        );
        assert!(
            !g.route_coordinates(profile, 21.0311, 105.8506, 21.03, 105.8506)
                .ok
        );
    }
    let reverse = |p| g.route_coordinates(p, 21.03, 105.8512, 21.03, 105.8506);
    assert!(reverse(Walk).ok && !reverse(Bike).ok);
    let detour = street(true).route_coordinates(Bike, 21.03, 105.8512, 21.03, 105.8506);
    assert!(detour.ok && detour.distance_m > 800.);
    assert_eq!(detour.coordinates[1], [105.853, 21.03]);
    assert_eq!(detour.coordinates[3], [105.85, 21.03]);
}

#[test]
fn both_partial_legs_and_their_junction_are_counted_once() {
    let route = street(false).route_coordinates(Bike, 21.03, 105.8515, 21.031, 105.853);
    assert!(route.ok);
    assert_eq!(route.coordinates.len(), 3);
    assert!((route.distance_m - 267.).abs() < 0.1);
    assert_eq!(route.maneuvers.len(), 3);
    assert!((route.maneuvers[0].distance_m - 156.).abs() < 0.1);
    assert!((route.maneuvers[1].distance_m - 111.).abs() < 0.1);
    assert!(route.maneuvers[1].instruction_vi.starts_with("Rẽ trái"));
}

#[test]
fn real_hanoi_long_one_way_midpoints_follow_the_allowed_direction() {
    let g = pilot();
    let e = g
        .edges
        .iter()
        .find(|e| e.from == 547 && e.to == 73 && RoutingGraph::edge_allowed(e, Bike))
        .unwrap();
    assert!(e.dist_m > 300.);
    assert!(!g
        .edges
        .iter()
        .any(|r| r.from == 73 && r.to == 547 && RoutingGraph::edge_allowed(r, Bike)));
    let a = g.nodes[e.from as usize];
    let b = g.nodes[e.to as usize];
    let at = |t: f64| (a.lat + (b.lat - a.lat) * t, a.lon + (b.lon - a.lon) * t);
    let (x, y) = at(0.35);
    let (u, v) = at(0.65);
    let forward = g.route_coordinates(Bike, x, y, u, v);
    let reverse = g.route_coordinates(Bike, u, v, x, y);
    assert!(forward.ok && (forward.distance_m - e.dist_m as f64 * 0.3).abs() < 0.1);
    assert!(haversine_m(x, y, forward.coordinates[0][1], forward.coordinates[0][0]) < 0.1);
    assert!(!reverse.ok || reverse.distance_m > forward.distance_m * 2.0);
}

#[test]
fn only_nonbranching_unnamed_bends_are_silent() {
    for profile in [Walk, Bike] {
        for (branch, crossing, named, expect) in [
            (false, false, false, false),
            (true, false, false, true),
            (false, true, false, true),
            (false, false, true, true),
        ] {
            let points = vec![
                GraphNode {
                    lat: 21.03,
                    lon: 105.85,
                },
                GraphNode {
                    lat: 21.031,
                    lon: 105.85,
                },
                GraphNode {
                    lat: 21.032,
                    lon: 105.8506,
                },
                GraphNode {
                    lat: 21.032,
                    lon: 105.8496,
                },
            ];
            let edge = |from, to| GraphEdge {
                from,
                to,
                flags: FLAG_WALK_ALLOWED | FLAG_BIKE_ALLOWED,
                hw_code: 1,
                name_id: 0,
                dist_m: 115.0,
            };
            let mut edges = vec![edge(0, 1), edge(1, 2)];
            if branch {
                edges.push(edge(1, 3));
            }
            if crossing {
                edges[1].flags |= FLAG_CROSSING;
            }
            if named {
                edges[1].name_id = 1;
            }
            let graph =
                RoutingGraph::from_raw(points, edges, vec![String::new(), "Phố Mới".to_string()]);
            let r = graph.route_coordinates(profile, 21.03, 105.85, 21.032, 105.8506);
            assert!(r.ok);
            assert_eq!(r.maneuvers.len(), if expect { 3 } else { 2 });
            assert_eq!(r.coordinates.len(), 3);
            assert!((r.distance_m - 230.0).abs() < 0.01);
            if expect {
                assert_eq!(r.maneuvers[1].lat, 21.031);
                assert_eq!(r.maneuvers[1].lon, 105.85);
                assert!(r.maneuvers[1].instruction_vi.starts_with("Rẽ chếch phải"));
                if named {
                    assert_eq!(r.maneuvers[1].street_name, "Phố Mới");
                }
            }
        }
    }
}

#[test]
fn pilot_preserves_actual_decisions_and_named_street_transitions() {
    let g = pilot();
    let walk = g.route_coordinates(Walk, 21.03155, 105.8525, 21.0242, 105.8576);
    let bike = g.route_coordinates(Bike, 21.03155, 105.8525, 21.0242, 105.8576);
    assert_eq!((walk.maneuvers.len(), bike.maneuvers.len()), (33, 11));
    println!(
        "Hồ Gươm walk {:.1} m, {} maneuvers; bike {:.1} m, {} maneuvers",
        walk.distance_m,
        walk.maneuvers.len(),
        bike.distance_m,
        bike.maneuvers.len()
    );
    let at = |r: &RouteResult, i: usize, action: &str| {
        let n = g.nodes[i];
        assert!(
            r.maneuvers
                .iter()
                .any(|m| m.lat == n.lat && m.lon == n.lon && m.instruction_vi == action),
            "Missing cue {action} at {i}"
        );
    };
    at(&walk, 7812, "Rẽ phải");
    at(&walk, 7968, "Rẽ trái");
    at(&walk, 984, "Rẽ trái vào Phố Lý Thái Tổ");
    at(&walk, 981, "Rẽ phải vào Quảng trường Cách mạng Tháng Tám");
    at(&walk, 11431, "Rẽ chếch phải");
    at(&bike, 2066, "Rẽ chếch phải vào Phố Đinh Tiên Hoàng");
    at(&bike, 549, "Rẽ trái vào Phố Đinh Tiên Hoàng");
    at(&bike, 0, "Tiếp tục đi thẳng vào Phố Tràng Tiền");
    at(&bike, 1434, "Rẽ phải vào Phố Lê Thánh Tông");
    for route in [walk, bike] {
        let mut matcher = RouteMatcher::new(&route);
        let mut prior = f64::INFINITY;
        let mut at = 0;
        let mut last = [0., 0.];
        for p in &route.coordinates {
            at += 1500;
            let m = matcher.match_fix(at, p[1], p[0], 3., None);
            assert!(m.on_route && m.valid_fix && !m.reroute_needed && m.remaining_m <= prior);
            assert!(m.next_vertex_idx < route.coordinates.len());
            prior = m.remaining_m;
            last = *p;
        }
        assert!(
            matcher
                .match_fix(at + 1500, last[1], last[0], 4., None)
                .arrived
        );
        assert!(
            !g.route_coordinates(route.profile, 16.0544, 108.2208, 16.061, 108.227)
                .ok
        );
    }
}

#[test]
fn inferred_speed_uses_retained_anchor_not_last_stationary_tick() {
    for (profile, speed, accuracy) in [
        (Walk, 0.4, 5.0),
        (Walk, 0.5, 15.0),
        (Walk, 1.35, 5.0),
        (Bike, 4.8, 5.0),
        (Bike, 4.2, 12.0),
    ] {
        let mut t = TrackingEngine::new(TrackingConfig::default());
        t.start("steady".into(), profile, 0, 0);
        let mut count = 0;
        for sample in 0..=60 {
            let at_ms = 1000 * (sample + 1);
            let f = GpsFix {
                monotonic_ms: at_ms,
                utc_ms: 1_700_000_000_000 + at_ms,
                lat: 21.03 + sample as f64 * speed / 111_195.0,
                lon: 105.85,
                accuracy_m: accuracy,
                speed_mps: None,
                bearing_deg: None,
            };
            let Some(point) = t.ingest_fix(f) else {
                continue;
            };
            if sample == 0 {
                continue;
            }
            count += 1;
            let inferred = point.speed_mps.unwrap();
            assert!((inferred - speed).abs() < 0.01, "{inferred} != {speed}");
            assert_eq!(Some(inferred), t.snapshot(None).last_speed_mps);
        }
        assert!(count >= 3);
        assert!((t.snapshot(None).distance_m - speed * 60.0).abs() < 0.6 * accuracy + 0.1);
    }
}

#[test]
fn changing_mode_cannot_relabel_a_live_or_recovered_track() {
    for (current, other) in [(Walk, Bike), (Bike, Walk)] {
        let mut t = TrackingEngine::new(TrackingConfig::default());
        assert!(t.start("trip".into(), current, 0, 0));
        t.set_profile(other);
        assert_eq!(t.snapshot(None).profile, current);
        let mut restored =
            TrackingEngine::from_checkpoint(TrackingConfig::default(), t.to_checkpoint());
        restored.set_profile(other);
        let profile = restored.snapshot(None).profile;
        assert_eq!(profile, current);
        assert!(export_gpx("trip", profile, &[])
            .contains(&format!("<type>{}</type>", current.as_str())));
    }
}

fn fixture(profile: TravelProfile, xy: &[(f64, f64)]) -> RouteResult {
    let coordinates = xy
        .iter()
        .map(|(x, y)| [x / 111_195., y / 111_195.])
        .collect::<Vec<_>>();
    let maneuvers = coordinates
        .iter()
        .enumerate()
        .map(|(index, p)| Maneuver {
            index,
            lat: p[1],
            lon: p[0],
            street_name: String::new(),
            distance_m: 0.,
            bearing_after: 0.,
            instruction_vi: if index == 0 {
                "Đi thẳng"
            } else if index + 1 == coordinates.len() {
                "Đến đích"
            } else {
                "Rẽ phải"
            }
            .into(),
        })
        .collect();
    RouteResult {
        ok: true,
        profile,
        coordinates,
        maneuvers,
        duration_s: 150.,
        distance_m: 208.,
        message_vi: None,
        error_code: None,
    }
}

#[test]
fn folded_route_cannot_jump_207_m_to_a_parallel_arm() {
    for profile in [Walk, Bike] {
        let r = fixture(profile, &[(0., 0.), (0., 100.), (8., 100.), (8., 0.)]);
        let mut matcher = RouteMatcher::new(&r);
        for (time, x, y) in [(1000, 0., 0.), (2000, 5., 1.), (3000, 5., 1.)] {
            let m = matcher.match_fix(time, y / 111_195., x / 111_195., 8., None);
            assert!(!m.arrived && m.on_route && m.along_route_m < 2. && m.remaining_m > 200.);
        }
        // After a real gap, reacquire and require new corroboration.
        assert!(
            !matcher
                .match_fix(78000, 1. / 111_195., 8. / 111_195., 4., None)
                .arrived
        );
        assert!(
            matcher
                .match_fix(79000, 0., 8. / 111_195., 4., None)
                .arrived
        );
    }
}

#[test]
fn slow_steps_do_not_skip_junction_and_cycling_cues_begin_earlier() {
    let route = |profile| fixture(profile, &[(0., 0.), (0., 100.), (100., 100.)]);
    for profile in [Walk, Bike] {
        let mut m = RouteMatcher::new(&route(profile));
        let first = m.match_fix(1000, 15. / 111_195., 0., 4., None);
        assert_eq!(first.voice_prompt_vi.is_some(), profile == Bike);
        let mut walk_cues = 0;
        for second in 1..=212 {
            let y = 15. + 0.4 * second as f64;
            let matched = m.match_fix(1000 + 1000 * second, y / 111_195., 0., 4., None);
            assert_eq!(matched.active_maneuver_idx, 1);
            if matched.voice_prompt_vi.is_some() {
                walk_cues += 1;
            }
        }
        if profile == Walk {
            assert_eq!(walk_cues, 2);
        }
        assert_eq!(
            m.match_fix(214000, 100. / 111_195., 5. / 111_195., 4., Some(90.))
                .active_maneuver_idx,
            2
        );
    }
}

#[test]
fn arrival_requires_a_route_a_passed_corner_and_distinct_fresh_accurate_fixes() {
    for profile in [Walk, Bike] {
        let mut empty = RouteMatcher::new(&fixture(profile, &[]));
        let invalid = empty.match_fix(1000, 0., 0., 4., None);
        assert!(!invalid.arrived && !invalid.valid_fix);
        let mut m = RouteMatcher::new(&fixture(profile, &[(0., 0.), (0., 100.), (6., 100.)]));
        for at in [1000, 2000, 3000] {
            let near = m.match_fix(at, 99. / 111_195., 0., 4., None);
            assert!(!near.arrived && near.active_maneuver_idx == 1);
        }
        for (at, accuracy) in [
            (4000, 4.),
            (4000, 4.),
            (3000, 4.),
            (5000, 21.),
            (6000, 4.),
            (18000, 4.),
        ] {
            assert!(
                !m.match_fix(at, 100. / 111_195., 6. / 111_195., accuracy, None)
                    .arrived
            );
        }
        assert!(
            m.match_fix(19000, 100. / 111_195., 6. / 111_195., 4., None)
                .arrived
        );
    }
}
