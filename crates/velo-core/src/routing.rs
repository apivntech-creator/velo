use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use crate::geo::{bearing_deg, haversine_m, point_to_segment_m, shortest_angle_delta};
use crate::tracking::TravelProfile;

pub const FLAG_WALK_ALLOWED: u16 = 1 << 0;
pub const FLAG_BIKE_ALLOWED: u16 = 1 << 2;
pub const FLAG_STEPS: u16 = 1 << 4;
pub const FLAG_CROSSING: u16 = 1 << 5;
pub const FLAG_SIDEWALK_OR_PARK: u16 = 1 << 6;
pub const FLAG_CYCLEWAY: u16 = 1 << 7;
pub const FLAG_BRIDGE: u16 = 1 << 8;
pub const FLAG_TUNNEL: u16 = 1 << 9;
pub const FLAG_ROUGH_OR_STEEP: u16 = 1 << 10;

#[derive(Debug, Clone, Copy)]
pub struct GraphNode {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct GraphEdge {
    pub from: u32,
    pub to: u32,
    pub dist_m: f32,
    pub flags: u16,
    pub hw_code: u8,
    pub name_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Maneuver {
    pub index: usize,
    pub instruction_vi: String,
    pub street_name: String,
    pub distance_m: f64,
    pub lat: f64,
    pub lon: f64,
    pub bearing_after: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteResult {
    pub ok: bool,
    pub error_code: Option<String>,
    pub message_vi: Option<String>,
    pub profile: TravelProfile,
    pub distance_m: f64,
    pub duration_s: f64,
    pub coordinates: Vec<[f64; 2]>, // [lon, lat]
    pub maneuvers: Vec<Maneuver>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct MatchState {
    pub valid_fix: bool,
    pub next_vertex_idx: usize,
    pub matched_lat: f64,
    pub matched_lon: f64,
    pub on_route: bool,
    pub distance_to_route_m: f64,
    pub along_route_m: f64,
    pub remaining_m: f64,
    pub active_maneuver_idx: usize,
    pub distance_to_next_maneuver_m: f64,
    pub next_instruction_vi: String,
    pub voice_prompt_vi: Option<String>,
    pub reroute_needed: bool,
    pub arrived: bool,
}

/// A point on the closest permitted street. Reverse travel needs its own edge.
#[derive(Clone, Copy)]
struct Projection {
    point: GraphNode,
    edge: u32,
    t: f64,
}

#[derive(Clone, Copy)]
struct Attachment {
    node: u32,
    partial: Option<(u32, f64)>, // directed edge and fraction traversed
}

pub struct RoutingGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub adj_offsets: Vec<u32>,
    pub adj_edges: Vec<u32>,
    pub strings: Vec<String>,
    pub bbox: [f64; 4], // [min_lon, min_lat, max_lon, max_lat]
    grid: HashMap<(i32, i32), Vec<u32>>,
}

#[derive(Clone, Copy)]
struct HeapItem {
    cost: f64,
    node: u32,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.cost.to_bits() == other.cost.to_bits() && self.node == other.node
    }
}
impl Eq for HeapItem {}
impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .partial_cmp(&self.cost)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.node.cmp(&other.node))
    }
}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl RoutingGraph {
    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() < 20 || &data[0..8] != b"VELOGPH1" {
            return Err("Invalid .velograph header".to_string());
        }
        let read_u32 =
            |off: usize| -> u32 { u32::from_le_bytes(data[off..off + 4].try_into().unwrap()) };
        let read_f32 =
            |off: usize| -> f32 { f32::from_le_bytes(data[off..off + 4].try_into().unwrap()) };
        let read_u16 =
            |off: usize| -> u16 { u16::from_le_bytes(data[off..off + 2].try_into().unwrap()) };

        let n_nodes = read_u32(8) as usize;
        let n_edges = read_u32(12) as usize;
        let n_strings = read_u32(16) as usize;

        let nodes_off = 20;
        let edges_off = nodes_off + n_nodes * 8;
        let str_off = edges_off + n_edges * 20;
        if data.len() < str_off {
            return Err("Truncated .velograph payload".to_string());
        }

        let mut nodes = Vec::with_capacity(n_nodes);
        let mut min_lon = f64::INFINITY;
        let mut min_lat = f64::INFINITY;
        let mut max_lon = f64::NEG_INFINITY;
        let mut max_lat = f64::NEG_INFINITY;
        for i in 0..n_nodes {
            let o = nodes_off + i * 8;
            let lat = read_f32(o) as f64;
            let lon = read_f32(o + 4) as f64;
            min_lon = min_lon.min(lon);
            max_lon = max_lon.max(lon);
            min_lat = min_lat.min(lat);
            max_lat = max_lat.max(lat);
            nodes.push(GraphNode { lat, lon });
        }

        let mut edges = Vec::with_capacity(n_edges);
        let mut deg = vec![0u32; n_nodes];
        for i in 0..n_edges {
            let o = edges_off + i * 20;
            let from = read_u32(o);
            let to = read_u32(o + 4);
            let dist_m = read_f32(o + 8);
            let flags = read_u16(o + 12);
            let hw_code = data[o + 14];
            let name_id = read_u32(o + 16);
            if (from as usize) < n_nodes && (to as usize) < n_nodes {
                deg[from as usize] += 1;
                edges.push(GraphEdge {
                    from,
                    to,
                    dist_m,
                    flags,
                    hw_code,
                    name_id,
                });
            }
        }

        let mut strings = Vec::with_capacity(n_strings);
        let mut cur = str_off;
        for _ in 0..n_strings {
            if cur + 2 > data.len() {
                return Err("Truncated string table".to_string());
            }
            let slen = read_u16(cur) as usize;
            cur += 2;
            if cur + slen > data.len() {
                return Err("Truncated string entry".to_string());
            }
            let s = String::from_utf8_lossy(&data[cur..cur + slen]).into_owned();
            strings.push(s);
            cur += slen;
        }

        let mut graph = Self {
            nodes,
            edges,
            adj_offsets: Vec::new(),
            adj_edges: Vec::new(),
            strings,
            bbox: [min_lon, min_lat, max_lon, max_lat],
            grid: HashMap::new(),
        };
        graph.build_indices();
        Ok(graph)
    }

    pub fn from_raw(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>, strings: Vec<String>) -> Self {
        let mut min_lon = f64::INFINITY;
        let mut min_lat = f64::INFINITY;
        let mut max_lon = f64::NEG_INFINITY;
        let mut max_lat = f64::NEG_INFINITY;
        for n in &nodes {
            min_lon = min_lon.min(n.lon);
            max_lon = max_lon.max(n.lon);
            min_lat = min_lat.min(n.lat);
            max_lat = max_lat.max(n.lat);
        }
        let mut graph = Self {
            nodes,
            edges,
            adj_offsets: Vec::new(),
            adj_edges: Vec::new(),
            strings,
            bbox: [min_lon, min_lat, max_lon, max_lat],
            grid: HashMap::new(),
        };
        graph.build_indices();
        graph
    }

    fn cell_of(lat: f64, lon: f64) -> (i32, i32) {
        // ~111 m grid cells
        ((lat * 1000.0).floor() as i32, (lon * 1000.0).floor() as i32)
    }

    fn build_indices(&mut self) {
        let n = self.nodes.len();
        let mut counts = vec![0u32; n];
        for e in &self.edges {
            counts[e.from as usize] += 1;
        }
        let mut offsets = vec![0u32; n + 1];
        for i in 0..n {
            offsets[i + 1] = offsets[i] + counts[i];
        }
        let mut adj = vec![0u32; self.edges.len()];
        let mut cursor = offsets.clone();
        for (ei, e) in self.edges.iter().enumerate() {
            let pos = cursor[e.from as usize] as usize;
            adj[pos] = ei as u32;
            cursor[e.from as usize] += 1;
        }
        self.adj_offsets = offsets;
        self.adj_edges = adj;

        self.grid.clear();
        for (ei, e) in self.edges.iter().enumerate() {
            let a = self.nodes[e.from as usize];
            let b = self.nodes[e.to as usize];
            let c1 = Self::cell_of(a.lat, a.lon);
            let c2 = Self::cell_of(b.lat, b.lon);
            // Don't miss the middle of a long link when searching a local
            // neighborhood. Keep malformed external links bounded.
            let steps = c1.0.abs_diff(c2.0).max(c1.1.abs_diff(c2.1)).clamp(1, 64);
            let mut previous = None;
            for i in 0..=steps {
                let t = i as f64 / steps as f64;
                let cell = Self::cell_of(a.lat + t * (b.lat - a.lat), a.lon + t * (b.lon - a.lon));
                if previous != Some(cell) {
                    self.grid.entry(cell).or_default().push(ei as u32);
                    previous = Some(cell);
                }
            }
        }
    }

    #[inline]
    pub fn edge_allowed(edge: &GraphEdge, profile: TravelProfile) -> bool {
        match profile {
            TravelProfile::Walk => (edge.flags & FLAG_WALK_ALLOWED) != 0,
            TravelProfile::Bike => {
                (edge.flags & FLAG_BIKE_ALLOWED) != 0 && (edge.flags & FLAG_STEPS) == 0
            }
        }
    }

    /// Profile cost factor >= 0.80 so heuristic `0.78 * haversine_m` is strictly admissible!
    #[inline]
    pub fn edge_cost(edge: &GraphEdge, profile: TravelProfile, length_only: bool) -> f64 {
        let d = (edge.dist_m as f64).max(0.01);
        if length_only {
            return d;
        }
        let mult = match profile {
            TravelProfile::Walk => {
                let mut m = 1.0;
                if (edge.flags & (FLAG_SIDEWALK_OR_PARK | FLAG_CROSSING)) != 0 {
                    m *= 0.86;
                } else if edge.hw_code >= 11 {
                    m *= 1.25; // main arterial less pleasant than park/footway
                }
                m
            }
            TravelProfile::Bike => {
                let mut m = 1.0;
                if (edge.flags & FLAG_CYCLEWAY) != 0 {
                    m *= 0.82;
                } else if edge.hw_code == 6 || edge.hw_code == 7 {
                    m *= 0.94;
                } else if edge.hw_code >= 12 {
                    m *= 1.18;
                }
                if (edge.flags & FLAG_ROUGH_OR_STEEP) != 0 {
                    m *= 1.30;
                }
                m
            }
        };
        d * mult
    }

    pub fn is_within_coverage(&self, lat: f64, lon: f64, margin_deg: f64) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        lon >= self.bbox[0] - margin_deg
            && lat >= self.bbox[1] - margin_deg
            && lon <= self.bbox[2] + margin_deg
            && lat <= self.bbox[3] + margin_deg
    }

    fn project(
        &self,
        lat: f64,
        lon: f64,
        profile: TravelProfile,
        radius: f64,
    ) -> Option<Projection> {
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }
        let (cx, cy) = Self::cell_of(lat, lon);
        let reach = ((radius / 100.0).ceil() as i32).clamp(1, 3);
        let mut best = None;
        let mut best_d = radius;
        for x in cx - reach..=cx + reach {
            for y in cy - reach..=cy + reach {
                let Some(list) = self.grid.get(&(x, y)) else {
                    continue;
                };
                for &ei in list {
                    let e = &self.edges[ei as usize];
                    if !Self::edge_allowed(e, profile) || !e.dist_m.is_finite() || e.dist_m <= 0. {
                        continue;
                    }
                    let a = self.nodes[e.from as usize];
                    let b = self.nodes[e.to as usize];
                    let (d, t, lat1, lon1) =
                        point_to_segment_m(lat, lon, a.lat, a.lon, b.lat, b.lon);
                    if d < best_d {
                        best_d = d;
                        // Avoid a phantom sub-centimeter maneuver at a node.
                        let (point, t) = if t * (e.dist_m as f64) < 0.05 {
                            (a, 0.)
                        } else if (1. - t) * (e.dist_m as f64) < 0.05 {
                            (b, 1.)
                        } else {
                            (
                                GraphNode {
                                    lat: lat1,
                                    lon: lon1,
                                },
                                t,
                            )
                        };
                        best = Some(Projection { point, edge: ei, t });
                    }
                }
            }
        }
        best
    }

    /// For callers explicitly requesting a node. Routing uses projections.
    pub fn snap_to_valid_node(
        &self,
        lat: f64,
        lon: f64,
        profile: TravelProfile,
        max_radius_m: f64,
    ) -> Option<u32> {
        let p = self.project(lat, lon, profile, max_radius_m)?;
        let e = self.edges[p.edge as usize];
        let id = if p.t < 0.5 { e.from } else { e.to };
        let n = self.nodes[id as usize];
        (haversine_m(lat, lon, n.lat, n.lon) <= max_radius_m).then_some(id)
    }

    /// Only consider directions along this exact link, never a parallel
    /// street. For a mid-link start go downstream; for an end come upstream.
    fn attachments(
        &self,
        p: Projection,
        profile: TravelProfile,
        departing: bool,
    ) -> Vec<Attachment> {
        let e = self.edges[p.edge as usize];
        if p.t == 0. || p.t == 1. {
            return vec![Attachment {
                node: if p.t == 0. { e.from } else { e.to },
                partial: None,
            }];
        }
        let mut result = Vec::with_capacity(2);
        for (a, b, t) in [(e.from, e.to, p.t), (e.to, e.from, 1. - p.t)] {
            let start = self.adj_offsets[a as usize] as usize;
            let stop = self.adj_offsets[a as usize + 1] as usize;
            let allowed = self.adj_edges[start..stop].iter().copied().filter(|i| {
                let edge = &self.edges[*i as usize];
                edge.to == b && Self::edge_allowed(edge, profile)
            });
            if let Some(id) = allowed.min_by(|l, r| {
                Self::edge_cost(&self.edges[*l as usize], profile, false)
                    .total_cmp(&Self::edge_cost(&self.edges[*r as usize], profile, false))
            }) {
                result.push(Attachment {
                    node: if departing { b } else { a },
                    partial: Some((id, if departing { 1. - t } else { t })),
                });
            }
        }
        result
    }

    /// Shortest path with A* (`use_heuristic = true`) or Dijkstra (`use_heuristic = false`).
    pub fn solve_path(
        &self,
        profile: TravelProfile,
        start: u32,
        goal: u32,
        length_only: bool,
        use_heuristic: bool,
    ) -> Option<(f64, Vec<u32>, Vec<u32>)> {
        if start == goal {
            return Some((0.0, vec![start], Vec::new()));
        }
        let n = self.nodes.len();
        let goal_node = self.nodes[goal as usize];
        let h_factor = if length_only { 1.0 } else { 0.80 };

        let mut g_score = vec![f64::INFINITY; n];
        let mut prev_node = vec![u32::MAX; n];
        let mut prev_edge = vec![u32::MAX; n];
        let mut closed = vec![false; n];
        let mut heap = BinaryHeap::new();

        g_score[start as usize] = 0.0;
        let h0 = if use_heuristic {
            let sn = self.nodes[start as usize];
            haversine_m(sn.lat, sn.lon, goal_node.lat, goal_node.lon) * h_factor
        } else {
            0.0
        };
        heap.push(HeapItem {
            cost: h0,
            node: start,
        });

        while let Some(HeapItem { node: u, .. }) = heap.pop() {
            if closed[u as usize] {
                continue;
            }
            if u == goal {
                let mut nodes_path = Vec::new();
                let mut edges_path = Vec::new();
                let mut cur = goal;
                while cur != start {
                    nodes_path.push(cur);
                    let pe = prev_edge[cur as usize];
                    edges_path.push(pe);
                    cur = prev_node[cur as usize];
                }
                nodes_path.push(start);
                nodes_path.reverse();
                edges_path.reverse();
                return Some((g_score[goal as usize], nodes_path, edges_path));
            }
            closed[u as usize] = true;

            let start_adj = self.adj_offsets[u as usize] as usize;
            let end_adj = self.adj_offsets[u as usize + 1] as usize;
            for &ei in &self.adj_edges[start_adj..end_adj] {
                let e = &self.edges[ei as usize];
                if !Self::edge_allowed(e, profile) {
                    continue;
                }
                let v = e.to;
                if closed[v as usize] {
                    continue;
                }
                let step_cost = Self::edge_cost(e, profile, length_only);
                let cand = g_score[u as usize] + step_cost;
                if cand < g_score[v as usize] {
                    g_score[v as usize] = cand;
                    prev_node[v as usize] = u;
                    prev_edge[v as usize] = ei;
                    let h = if use_heuristic {
                        let vn = self.nodes[v as usize];
                        haversine_m(vn.lat, vn.lon, goal_node.lat, goal_node.lon) * h_factor
                    } else {
                        0.0
                    };
                    heap.push(HeapItem {
                        cost: cand + h,
                        node: v,
                    });
                }
            }
        }
        None
    }

    pub fn route_coordinates(
        &self,
        profile: TravelProfile,
        start_lat: f64,
        start_lon: f64,
        end_lat: f64,
        end_lon: f64,
    ) -> RouteResult {
        let fail = |code: &str, msg: &str| RouteResult {
            ok: false,
            error_code: Some(code.into()),
            message_vi: Some(msg.into()),
            profile,
            distance_m: 0.,
            duration_s: 0.,
            coordinates: Vec::new(),
            maneuvers: Vec::new(),
        };
        if !self.is_within_coverage(start_lat, start_lon, 0.002)
            || !self.is_within_coverage(end_lat, end_lon, 0.002)
        {
            return fail("outside_coverage", "Chưa có dữ liệu định tuyến tại đây");
        }
        let (Some(start), Some(end)) = (
            self.project(start_lat, start_lon, profile, 50.0),
            self.project(end_lat, end_lon, profile, 50.0),
        ) else {
            return fail(
                "no_nearby_edge",
                "Không có đường phù hợp trong bán kính 50 m.",
            );
        };
        let (a, b) = (start.point, end.point);
        if haversine_m(a.lat, a.lon, b.lat, b.lon) < 1.0 {
            return fail(
                "same_node",
                "Điểm xuất phát và đích trùng nhau trên bản đồ.",
            );
        }
        let starts = self.attachments(start, profile, true);
        let ends = self.attachments(end, profile, false);
        let cost = |(idx, fraction): (u32, f64)| {
            Self::edge_cost(&self.edges[idx as usize], profile, false) * fraction
        };
        let mut best_cost = f64::INFINITY;
        let mut legs = Vec::new();
        // Direct same-edge travel is legal only in the chosen direction.
        // Otherwise join permitted partial legs through the original graph.
        for from in &starts {
            for to in &ends {
                if let (Some((i, l)), Some((j, r))) = (from.partial, to.partial) {
                    let fraction = l + r - 1.0;
                    if i == j && fraction > 0.0 && cost((i, fraction)) < best_cost {
                        best_cost = cost((i, fraction));
                        legs = vec![(i, fraction)];
                    }
                }
                let prefix = from.partial.map_or(0.0, cost);
                let suffix = to.partial.map_or(0.0, cost);
                if prefix + suffix >= best_cost {
                    continue;
                }
                let Some((middle, _, path)) =
                    self.solve_path(profile, from.node, to.node, false, true)
                else {
                    continue;
                };
                if prefix + middle + suffix < best_cost {
                    best_cost = prefix + middle + suffix;
                    legs.clear();
                    legs.extend(from.partial);
                    legs.extend(path.into_iter().map(|i| (i, 1.0)));
                    legs.extend(to.partial);
                }
            }
        }
        if legs.is_empty() {
            return fail(
                "unreachable",
                "Không tìm thấy tuyến đường hợp lệ cho phương tiện đã chọn",
            );
        }
        let count = legs.len();
        let mut coords = Vec::with_capacity(count + 1);
        coords.push([a.lon, a.lat]);
        for (i, leg) in legs.iter_mut().enumerate() {
            let edge = self.edges[leg.0 as usize];
            let point = if i + 1 == count {
                b
            } else {
                self.nodes[edge.to as usize]
            };
            coords.push([point.lon, point.lat]);
            leg.1 *= edge.dist_m as f64;
        }
        let total_m = legs.iter().map(|(_, d)| d).sum::<f64>();
        let speed_mps = match profile {
            TravelProfile::Walk => 1.35, // ~4.86 km/h
            TravelProfile::Bike => 4.20, // ~15.1 km/h
        };
        let duration_s = total_m / speed_mps;
        let maneuvers = self.extract_maneuvers(&coords, &legs, profile);

        RouteResult {
            ok: true,
            error_code: None,
            message_vi: None,
            profile,
            distance_m: total_m,
            duration_s,
            coordinates: coords,
            maneuvers,
        }
    }

    fn extract_maneuvers(
        &self,
        coords: &[[f64; 2]],
        legs: &[(u32, f64)],
        profile: TravelProfile,
    ) -> Vec<Maneuver> {
        debug_assert_eq!(coords.len(), legs.len() + 1);
        let mut out = Vec::new();
        let edge_bearing = |ei: u32| -> f64 {
            let e = &self.edges[ei as usize];
            let a = self.nodes[e.from as usize];
            let b = self.nodes[e.to as usize];
            bearing_deg(a.lat, a.lon, b.lat, b.lon)
        };
        let edge_name = |ei: u32| -> String {
            let id = self.edges[ei as usize].name_id as usize;
            self.strings.get(id).cloned().unwrap_or_default()
        };

        let first_e = legs[0].0;
        let first_street = edge_name(first_e);
        let mut accum_dist = legs[0].1;
        let mut prev_b = edge_bearing(first_e);

        out.push(Maneuver {
            index: 0,
            instruction_vi: if first_street.is_empty() {
                "Đi thẳng theo lộ trình".to_string()
            } else {
                format!("Đi vào {first_street}")
            },
            street_name: first_street.clone(),
            distance_m: accum_dist,
            lat: coords[0][1],
            lon: coords[0][0],
            bearing_after: prev_b,
        });

        let mut prev_name = first_street;
        for (idx, &(ei, step_d)) in legs.iter().enumerate().skip(1) {
            let b = edge_bearing(ei);
            let delta = shortest_angle_delta(prev_b, b);
            let sname = edge_name(ei);

            let turn_cmd = if delta >= 45.0 && delta <= 135.0 {
                Some("Rẽ phải")
            } else if delta > 22.0 && delta < 45.0 {
                Some("Rẽ chếch phải")
            } else if delta <= -45.0 && delta >= -135.0 {
                Some("Rẽ trái")
            } else if delta < -22.0 && delta > -45.0 {
                Some("Rẽ chếch trái")
            } else if delta.abs() > 135.0 {
                Some("Quay đầu")
            } else {
                None
            };

            let name_changed = !sname.is_empty() && sname != prev_name;
            // Only silence shallow bends with identical unnamed through-links.
            // A branch, road transition, crossing or sharp turn is a decision.
            let incoming = &self.edges[legs[idx - 1].0 as usize];
            let outgoing = &self.edges[ei as usize];
            let pivot = outgoing.from as usize;
            let shape_only = delta.abs() < 45.0
                && sname.is_empty()
                && incoming.name_id == outgoing.name_id
                && incoming.hw_code == outgoing.hw_code
                && incoming.flags == outgoing.flags
                && outgoing.flags & (FLAG_CROSSING | FLAG_STEPS | FLAG_BRIDGE | FLAG_TUNNEL) == 0
                && incoming.from != outgoing.to
                && self.adj_edges
                    [self.adj_offsets[pivot] as usize..self.adj_offsets[pivot + 1] as usize]
                    .iter()
                    .all(|id| {
                        let option = &self.edges[*id as usize];
                        option.to == incoming.from
                            || option.to == outgoing.to
                            || !Self::edge_allowed(option, profile)
                    });
            if (turn_cmd.is_some() && !shape_only) || (name_changed && accum_dist > 25.0) {
                if let Some(last) = out.last_mut() {
                    last.distance_m = accum_dist;
                }

                let action = turn_cmd.unwrap_or("Tiếp tục đi thẳng");
                let instr = if sname.is_empty() {
                    action.to_string()
                } else {
                    format!("{action} vào {sname}")
                };
                out.push(Maneuver {
                    index: out.len(),
                    instruction_vi: instr,
                    street_name: sname.clone(),
                    distance_m: step_d,
                    lat: coords[idx][1],
                    lon: coords[idx][0],
                    bearing_after: b,
                });
                accum_dist = step_d;
            } else {
                accum_dist += step_d;
            }
            prev_b = b;
            if !sname.is_empty() {
                prev_name = sname;
            }
        }
        if let Some(last) = out.last_mut() {
            last.distance_m = accum_dist;
        }
        if let Some(ln) = coords.last() {
            out.push(Maneuver {
                index: out.len(),
                instruction_vi: "Đến đích".to_string(),
                street_name: String::new(),
                distance_m: 0.0,
                lat: ln[1],
                lon: ln[0],
                bearing_after: prev_b,
            });
        }
        out
    }
}

/// Stateful route matcher with sustained deviation detection and prompt deduplication.
pub struct RouteMatcher {
    profile: TravelProfile,
    navigable: bool,
    last_fix_ms: Option<i64>,
    near_destination_since_ms: Option<i64>,
    coords: Vec<[f64; 2]>, // [lon, lat]
    cum_m: Vec<f64>,
    maneuvers: Vec<Maneuver>,
    maneuver_along_m: Vec<f64>,
    last_along_m: f64,
    off_route_streak: u32,
    off_route_start_ms: Option<i64>,
    spoken_tier: HashMap<usize, u8>, // maneuver_idx -> bitmask (1=far, 2=near, 4=arrived)
}

impl RouteMatcher {
    pub fn new(route: &RouteResult) -> Self {
        let mut cum_m = Vec::with_capacity(route.coordinates.len());
        let mut total = 0.0;
        for (i, c) in route.coordinates.iter().enumerate() {
            if i > 0 {
                let p = route.coordinates[i - 1];
                total += haversine_m(p[1], p[0], c[1], c[0]);
            }
            cum_m.push(total);
        }
        let mut maneuver_along_m = Vec::with_capacity(route.maneuvers.len());
        // Prefer route order at repeated intersections.
        let mut cursor = 0;
        for m in &route.maneuvers {
            if let Some(offset) = route.coordinates[cursor..]
                .iter()
                .position(|p| *p == [m.lon, m.lat])
            {
                cursor += offset;
                maneuver_along_m.push(cum_m[cursor]);
                cursor += 1;
                continue;
            }
            let mut best_along = 0.0;
            let mut best_d = f64::INFINITY;
            for i in 1..route.coordinates.len() {
                let a = route.coordinates[i - 1];
                let b = route.coordinates[i];
                let (d, t, _, _) = point_to_segment_m(m.lat, m.lon, a[1], a[0], b[1], b[0]);
                if d < best_d {
                    best_d = d;
                    best_along = cum_m[i - 1] + t * (cum_m[i] - cum_m[i - 1]);
                }
            }
            maneuver_along_m.push(best_along);
        }
        Self {
            profile: route.profile,
            navigable: route.ok && route.coordinates.len() >= 2 && total.is_finite() && total > 0.0,
            last_fix_ms: None,
            near_destination_since_ms: None,
            coords: route.coordinates.clone(),
            cum_m,
            maneuvers: route.maneuvers.clone(),
            maneuver_along_m,
            last_along_m: 0.0,
            off_route_streak: 0,
            off_route_start_ms: None,
            spoken_tier: HashMap::new(),
        }
    }

    pub fn match_fix(
        &mut self,
        monotonic_ms: i64,
        lat: f64,
        lon: f64,
        accuracy_m: f64,
        heading_deg: Option<f64>,
    ) -> MatchState {
        let total_m = *self.cum_m.last().unwrap_or(&0.0);
        if !self.navigable
            || monotonic_ms < 0
            || self.last_fix_ms.is_some_and(|t| monotonic_ms <= t)
        {
            return MatchState::default();
        }
        if !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
            || !(0.0..=35.0).contains(&accuracy_m)
        {
            self.near_destination_since_ms = None;
            return MatchState::default();
        }
        let elapsed = self.last_fix_ms.map_or(0, |t| monotonic_ms - t);
        if elapsed > 10_000 {
            self.off_route_streak = 0;
            self.off_route_start_ms = None;
            self.near_destination_since_ms = None;
        }
        self.last_fix_ms = Some(monotonic_ms);

        // At a folded route, the destination may be just across a narrow
        // street from the origin. Prefer the nearby, reachable arm while
        // its residual is consistent with this fix's accuracy. Don't
        // hard-lock after a real signal gap or when no local arm fits.
        let horizon = self.last_along_m
            + self.profile.max_speed_mps() * elapsed as f64 / 1000.
            + (2. * accuracy_m).max(10.);
        let mut local = None;
        let mut local_score = f64::INFINITY;
        let mut best_score = f64::INFINITY;
        let mut best_dist = f64::INFINITY;
        let mut best_along = self.last_along_m;

        for i in 1..self.coords.len() {
            let a = self.coords[i - 1];
            let b = self.coords[i];
            let (d, t, _, _) = point_to_segment_m(lat, lon, a[1], a[0], b[1], b[0]);
            let seg_along = self.cum_m[i - 1] + t * (self.cum_m[i] - self.cum_m[i - 1]);
            // Continuity & heading weighting
            let mut score = d;
            if seg_along + 20.0 < self.last_along_m {
                score += 18.0;
            }
            if let Some(hdg) = heading_deg.filter(|h| h.is_finite()) {
                let seg_b = bearing_deg(a[1], a[0], b[1], b[0]);
                let h_diff = shortest_angle_delta(hdg, seg_b).abs();
                if h_diff > 75.0 {
                    score += (h_diff - 75.0) * 0.25;
                }
            }
            if elapsed <= 10_000
                && seg_along <= horizon
                && seg_along + 20. >= self.last_along_m
                && d <= accuracy_m.max(5.)
                && score < local_score
            {
                local = Some((d, seg_along));
                local_score = score;
            }
            if score < best_score {
                best_score = score;
                best_dist = d;
                best_along = seg_along;
            }
        }

        if best_along > horizon {
            if let Some((d, along)) = local {
                best_dist = d;
                best_along = along;
            }
        }
        let off_threshold = (accuracy_m * 1.5).max(28.0);
        let on_route = best_dist <= off_threshold;
        if on_route {
            self.last_along_m = self.last_along_m.max(best_along);
            self.off_route_streak = 0;
            self.off_route_start_ms = None;
        } else {
            self.off_route_streak += 1;
            if self.off_route_start_ms.is_none() {
                self.off_route_start_ms = Some(monotonic_ms);
            }
        }

        let off_dur_ms = self
            .off_route_start_ms
            .map(|s| monotonic_ms - s)
            .unwrap_or(0);
        let reroute_needed = !on_route && self.off_route_streak >= 3 && off_dur_ms >= 8_000;

        let remaining_m = (total_m - self.last_along_m).max(0.0);
        let end = self.coords[self.coords.len() - 1];
        let passed_turns = self.maneuvers.len() <= 2
            || remaining_m < 0.05
            || self.last_along_m > self.maneuver_along_m[self.maneuvers.len() - 2] + 1.;
        let near_end = on_route
            && passed_turns
            && accuracy_m <= 18.
            && remaining_m <= 15.
            && self.last_along_m >= 0.5 * total_m
            && haversine_m(lat, lon, end[1], end[0]) <= 15.;
        let arrived = if near_end {
            let since = self.near_destination_since_ms.get_or_insert(monotonic_ms);
            monotonic_ms - *since >= 900
        } else {
            self.near_destination_since_ms = None;
            false
        };

        // Active upcoming maneuver
        let mut next_idx = self.maneuvers.len().saturating_sub(1);
        for (i, &m_along) in self.maneuver_along_m.iter().enumerate() {
            if i > 0 && remaining_m >= 0.05 && m_along + 1.0 >= self.last_along_m {
                next_idx = i;
                break;
            }
        }
        let dist_next = self
            .maneuver_along_m
            .get(next_idx)
            .map(|a| (a - self.last_along_m).max(0.0))
            .unwrap_or(remaining_m);
        let instr = self
            .maneuvers
            .get(next_idx)
            .map(|m| m.instruction_vi.clone())
            .unwrap_or_else(|| "Đến đích".to_string());

        // Deduplicated TTS cue
        let mut voice_prompt_vi = None;
        let seen = self.spoken_tier.entry(next_idx).or_insert(0);
        let (prepare_m, turn_m) = match self.profile {
            TravelProfile::Walk => (45., 8.),
            TravelProfile::Bike => (110., 24.),
        };
        let destination = next_idx + 1 >= self.maneuvers.len();
        if arrived && (*seen & 4) == 0 {
            *seen |= 4;
            voice_prompt_vi = Some("Bạn đã đến đích".to_string());
        } else if !destination && on_route && dist_next <= turn_m && (*seen & 2) == 0 {
            *seen |= 2;
            voice_prompt_vi = Some(if dist_next <= 3. {
                instr.clone()
            } else {
                format!("Còn {} mét, {}", dist_next.round() as i32, instr)
            });
        } else if !destination
            && on_route
            && dist_next > 1.5 * turn_m
            && dist_next <= prepare_m
            && (*seen & 1) == 0
        {
            *seen |= 1;
            voice_prompt_vi = Some(format!("Trong {} mét, {}", dist_next.round() as i32, instr));
        }

        let next_vertex_idx = self
            .cum_m
            .partition_point(|d| *d <= self.last_along_m)
            .clamp(1, self.coords.len() - 1);
        let a = self.coords[next_vertex_idx - 1];
        let b = self.coords[next_vertex_idx];
        let start = self.cum_m[next_vertex_idx - 1];
        let portion = ((self.last_along_m - start)
            / (self.cum_m[next_vertex_idx] - start).max(0.001))
        .clamp(0., 1.);
        MatchState {
            valid_fix: true,
            next_vertex_idx,
            matched_lat: a[1] + portion * (b[1] - a[1]),
            matched_lon: a[0] + portion * (b[0] - a[0]),
            on_route,
            distance_to_route_m: best_dist,
            along_route_m: self.last_along_m,
            remaining_m,
            active_maneuver_idx: next_idx,
            distance_to_next_maneuver_m: dist_next,
            next_instruction_vi: instr,
            voice_prompt_vi,
            reroute_needed,
            arrived,
        }
    }
}
