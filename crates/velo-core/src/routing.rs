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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchState {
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
        let read_u32 = |off: usize| -> u32 {
            u32::from_le_bytes(data[off..off + 4].try_into().unwrap())
        };
        let read_f32 = |off: usize| -> f32 {
            f32::from_le_bytes(data[off..off + 4].try_into().unwrap())
        };
        let read_u16 = |off: usize| -> u16 {
            u16::from_le_bytes(data[off..off + 2].try_into().unwrap())
        };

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
            self.grid.entry(c1).or_default().push(ei as u32);
            if c2 != c1 {
                self.grid.entry(c2).or_default().push(ei as u32);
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

    /// Snap coordinate within `max_radius_m` ONLY to edges permitted for `profile`!
    pub fn snap_to_valid_node(
        &self,
        lat: f64,
        lon: f64,
        profile: TravelProfile,
        max_radius_m: f64,
    ) -> Option<u32> {
        let (cx, cy) = Self::cell_of(lat, lon);
        let search_cells = ((max_radius_m / 100.0).ceil() as i32).clamp(1, 3);
        let mut best_node = None;
        let mut best_dist = max_radius_m;

        for dx in -search_cells..=search_cells {
            for dy in -search_cells..=search_cells {
                if let Some(list) = self.grid.get(&(cx + dx, cy + dy)) {
                    for &ei in list {
                        let e = &self.edges[ei as usize];
                        if !Self::edge_allowed(e, profile) {
                            continue;
                        }
                        let a = self.nodes[e.from as usize];
                        let b = self.nodes[e.to as usize];
                        let (d, t, _, _) = point_to_segment_m(lat, lon, a.lat, a.lon, b.lat, b.lon);
                        if d < best_dist {
                            best_dist = d;
                            best_node = Some(if t < 0.5 { e.from } else { e.to });
                        }
                    }
                }
            }
        }
        best_node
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
        heap.push(HeapItem { cost: h0, node: start });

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
        if !self.is_within_coverage(start_lat, start_lon, 0.002)
            || !self.is_within_coverage(end_lat, end_lon, 0.002)
        {
            return RouteResult {
                ok: false,
                error_code: Some("outside_coverage".to_string()),
                message_vi: Some("Chưa có dữ liệu định tuyến tại đây".to_string()),
                profile,
                distance_m: 0.0,
                duration_s: 0.0,
                coordinates: Vec::new(),
                maneuvers: Vec::new(),
            };
        }

        let Some(start_node) = self.snap_to_valid_node(start_lat, start_lon, profile, 160.0) else {
            return RouteResult {
                ok: false,
                error_code: Some("outside_coverage".to_string()),
                message_vi: Some("Chưa có dữ liệu định tuyến tại đây".to_string()),
                profile,
                distance_m: 0.0,
                duration_s: 0.0,
                coordinates: Vec::new(),
                maneuvers: Vec::new(),
            };
        };
        let Some(end_node) = self.snap_to_valid_node(end_lat, end_lon, profile, 160.0) else {
            return RouteResult {
                ok: false,
                error_code: Some("outside_coverage".to_string()),
                message_vi: Some("Chưa có dữ liệu định tuyến tại đây".to_string()),
                profile,
                distance_m: 0.0,
                duration_s: 0.0,
                coordinates: Vec::new(),
                maneuvers: Vec::new(),
            };
        };

        let Some((_, nodes_path, edges_path)) =
            self.solve_path(profile, start_node, end_node, false, true)
        else {
            return RouteResult {
                ok: false,
                error_code: Some("unreachable".to_string()),
                message_vi: Some(
                    "Không tìm thấy tuyến đường hợp lệ cho phương tiện đã chọn".to_string(),
                ),
                profile,
                distance_m: 0.0,
                duration_s: 0.0,
                coordinates: Vec::new(),
                maneuvers: Vec::new(),
            };
        };

        let mut coords = Vec::with_capacity(nodes_path.len());
        for &ni in &nodes_path {
            let gn = self.nodes[ni as usize];
            coords.push([gn.lon, gn.lat]);
        }
        let mut total_m = 0.0;
        for &ei in &edges_path {
            total_m += self.edges[ei as usize].dist_m as f64;
        }
        let speed_mps = match profile {
            TravelProfile::Walk => 1.35, // ~4.86 km/h
            TravelProfile::Bike => 4.20, // ~15.1 km/h
        };
        let duration_s = total_m / speed_mps;
        let maneuvers = self.extract_maneuvers(&nodes_path, &edges_path);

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

    fn extract_maneuvers(&self, nodes_path: &[u32], edges_path: &[u32]) -> Vec<Maneuver> {
        let mut out = Vec::new();
        if edges_path.is_empty() {
            if let Some(&n0) = nodes_path.first() {
                let gn = self.nodes[n0 as usize];
                out.push(Maneuver {
                    index: 0,
                    instruction_vi: "Đến đích".to_string(),
                    street_name: String::new(),
                    distance_m: 0.0,
                    lat: gn.lat,
                    lon: gn.lon,
                    bearing_after: 0.0,
                });
            }
            return out;
        }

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

        let first_e = edges_path[0];
        let first_n = self.nodes[nodes_path[0] as usize];
        let first_street = edge_name(first_e);
        let mut accum_dist = self.edges[first_e as usize].dist_m as f64;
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
            lat: first_n.lat,
            lon: first_n.lon,
            bearing_after: prev_b,
        });

        let mut prev_name = first_street;
        for idx in 1..edges_path.len() {
            let ei = edges_path[idx];
            let b = edge_bearing(ei);
            let delta = shortest_angle_delta(prev_b, b);
            let sname = edge_name(ei);
            let step_d = self.edges[ei as usize].dist_m as f64;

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
            if turn_cmd.is_some() || (name_changed && accum_dist > 25.0) {
                if let Some(last) = out.last_mut() {
                    last.distance_m = accum_dist;
                }
                let node = self.nodes[self.edges[ei as usize].from as usize];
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
                    lat: node.lat,
                    lon: node.lon,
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
        if let Some(&last_n_idx) = nodes_path.last() {
            let ln = self.nodes[last_n_idx as usize];
            out.push(Maneuver {
                index: out.len(),
                instruction_vi: "Đến đích".to_string(),
                street_name: String::new(),
                distance_m: 0.0,
                lat: ln.lat,
                lon: ln.lon,
                bearing_after: prev_b,
            });
        }
        out
    }
}

/// Stateful route matcher with sustained deviation detection and prompt deduplication.
pub struct RouteMatcher {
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
        for m in &route.maneuvers {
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
        if self.coords.len() < 2 {
            return MatchState {
                on_route: false,
                distance_to_route_m: 0.0,
                along_route_m: 0.0,
                remaining_m: 0.0,
                active_maneuver_idx: 0,
                distance_to_next_maneuver_m: 0.0,
                next_instruction_vi: "Đến đích".to_string(),
                voice_prompt_vi: None,
                reroute_needed: false,
                arrived: true,
            };
        }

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
            if score < best_score {
                best_score = score;
                best_dist = d;
                best_along = seg_along;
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
        let arrived = remaining_m <= 15.0 && on_route;

        // Active upcoming maneuver
        let mut next_idx = self.maneuvers.len().saturating_sub(1);
        for (i, &m_along) in self.maneuver_along_m.iter().enumerate() {
            if m_along > self.last_along_m + 6.0 {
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
        if arrived && (*seen & 4) == 0 {
            *seen |= 4;
            voice_prompt_vi = Some("Bạn đã đến đích".to_string());
        } else if on_route && dist_next <= 25.0 && (*seen & 2) == 0 {
            *seen |= 2;
            voice_prompt_vi = Some(instr.clone());
        } else if on_route && dist_next > 35.0 && dist_next <= 100.0 && (*seen & 1) == 0 {
            *seen |= 1;
            voice_prompt_vi = Some(format!("Trong {} mét, {}", dist_next.round() as i32, instr));
        }

        MatchState {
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
