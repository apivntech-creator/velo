//! Bounded two-shard proof for directed edges and via-node turns, not a national
//! pack reader. Input is local. The caller must authenticate the catalog:
//! its hashes protect against damaged or mixed bytes, not a hostile publisher.
use crate::{
    geo::haversine_m,
    routing::{
        GraphEdge, GraphNode, RoutingGraph, FLAG_BIKE_ALLOWED, FLAG_BRIDGE, FLAG_CROSSING,
        FLAG_CYCLEWAY, FLAG_ROUGH_OR_STEEP, FLAG_SIDEWALK_OR_PARK, FLAG_STEPS, FLAG_TUNNEL,
        FLAG_WALK_ALLOWED,
    },
    tracking::TravelProfile,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

mod turns;
use turns::{Rule, Turns};
const EDGE_SCHEMA: u16 = 1;
const TURN_SCHEMA: u16 = 2;
const PROFILES: u16 = FLAG_WALK_ALLOWED | FLAG_BIKE_ALLOWED;
const KNOWN_FLAGS: u16 = PROFILES
    | FLAG_STEPS
    | FLAG_CROSSING
    | FLAG_SIDEWALK_OR_PARK
    | FLAG_CYCLEWAY
    | FLAG_BRIDGE
    | FLAG_TUNNEL
    | FLAG_ROUGH_OR_STEEP;
const CATALOG_LIMIT: usize = 32 * 1024;
const SHARD_LIMIT: usize = 512 * 1024;
const MAX_NODES: usize = 4096;
const MAX_EDGES: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackError {
    Malformed,
    Limit,
    IncompatibleVersion,
    Coverage,
    WrongNeighbor,
    Missing(u32),
    Integrity(u32),
    PortalMismatch,
    InvalidTopology,
    UnsupportedTurn,
    InvalidTurn,
    InvalidIncoming,
    ProfileUnavailable,
    UnknownAnchor(u64),
    SameAnchor,
    Unreachable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u16,
    snapshot: u64,
    semantics: String,
    shards: [Entry; 2],
    portals: Vec<u64>,
    #[serde(default, deserialize_with = "turns::nonnull")]
    turns: Option<Vec<Rule>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: u32,
    neighbor: u32,
    bounds: Bounds,
    profiles: u16,
    bytes: usize,
    sha256: String,
}

#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Bounds {
    west: i32,
    south: i32,
    east: i32,
    north: i32,
}

impl Bounds {
    fn valid(self) -> bool {
        self.west >= -1_800_000_000
            && self.east <= 1_800_000_000
            && self.south >= -900_000_000
            && self.north <= 900_000_000
            && self.west < self.east
            && self.south < self.north
    }
    fn adjacent(self, b: Self) -> bool {
        let vertical = (self.east == b.west || self.west == b.east)
            && self.south.max(b.south) < self.north.min(b.north);
        let horizontal = (self.north == b.south || self.south == b.north)
            && self.west.max(b.west) < self.east.min(b.east);
        vertical || horizontal
    }
    fn contains(self, p: Point) -> bool {
        (self.south..=self.north).contains(&p.lat_e7) && (self.west..=self.east).contains(&p.lon_e7)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    schema: u16,
    snapshot: u64,
    id: u32,
    neighbor: u32,
    bounds: Bounds,
    profiles: u16,
    nodes: Vec<Point>,
    edges: Vec<Link>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    id: u64,
    lat_e7: i32,
    lon_e7: i32,
}

impl Point {
    fn graph_node(self) -> GraphNode {
        GraphNode {
            lat: f64::from(self.lat_e7) / 1e7,
            lon: f64::from(self.lon_e7) / 1e7,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    id: u64,
    from: u64,
    to: u64,
    flags: u16,
    hw_code: u8,
}

/// An immutable query against exactly two verified shards. No implicit
/// connectors, ferries, reverse links, or endpoint snapping across barriers.
pub struct Corridor {
    graph: RoutingGraph,
    turns: Option<Turns>,
    nodes: Vec<u64>,
    edges: Vec<u64>,
    profiles: u16,
    snapshot: u64,
}

#[derive(Debug)]
pub struct Path {
    pub snapshot: u64,
    pub node_ids: Vec<u64>,
    pub edge_ids: Vec<u64>,
    pub meters: f64,
    pub profile_cost: f64,
}

impl Corridor {
    /// Read only the pair nominated by a trusted catalog. The reader can
    /// borrow bounded slices from local files, never receives arbitrary paths.
    pub fn open<'a>(
        catalog: &[u8],
        expected_snapshot: u64,
        read: impl FnMut(u32) -> Option<&'a [u8]>,
    ) -> Result<Self, PackError> {
        Self::load(catalog, expected_snapshot, read, EDGE_SCHEMA)
    }

    /// Separate entry point: a turn-aware caller never silently falls back
    /// to a v1 edge-only catalog. The trusted catalog owns all pair rules.
    pub fn open_turns<'a>(
        catalog: &[u8],
        expected_snapshot: u64,
        read: impl FnMut(u32) -> Option<&'a [u8]>,
    ) -> Result<Self, PackError> {
        Self::load(catalog, expected_snapshot, read, TURN_SCHEMA)
    }

    fn load<'a>(
        catalog: &[u8],
        expected_snapshot: u64,
        mut read: impl FnMut(u32) -> Option<&'a [u8]>,
        schema: u16,
    ) -> Result<Self, PackError> {
        use PackError::*;
        if catalog.len() > CATALOG_LIMIT {
            return Err(Limit);
        }
        let m: Manifest = serde_json::from_slice(catalog).map_err(|_| Malformed)?;
        if m.schema != schema
            || m.snapshot == 0
            || m.snapshot != expected_snapshot
            || !matches!(
                (schema, m.semantics.as_str(), m.turns.is_some()),
                (EDGE_SCHEMA, "directed-edge-v1", false)
                    | (TURN_SCHEMA, "directed-via-node-v2", true)
            )
        {
            return Err(IncompatibleVersion);
        }
        let [a, b] = &m.shards;
        if a.id == 0 || b.id == 0 || a.id == b.id || a.neighbor != b.id || b.neighbor != a.id {
            return Err(WrongNeighbor);
        }
        if !a.bounds.valid() || !b.bounds.valid() || !a.bounds.adjacent(b.bounds) {
            return Err(Coverage);
        }
        for spec in &m.shards {
            if spec.bytes == 0 || spec.bytes > SHARD_LIMIT {
                return Err(Limit);
            }
            if spec.profiles == 0 || spec.profiles & !PROFILES != 0 {
                return Err(ProfileUnavailable);
            }
        }
        let portals: BTreeSet<_> = m.portals.iter().copied().collect();
        if portals.len() != m.portals.len() || portals.contains(&0) {
            return Err(PortalMismatch);
        }
        let mut shared = BTreeSet::new();
        let mut points = BTreeMap::new();
        let mut links = BTreeMap::new();
        for spec in &m.shards {
            let raw = read(spec.id).ok_or(Missing(spec.id))?;
            if raw.len() != spec.bytes || format!("{:x}", Sha256::digest(raw)) != spec.sha256 {
                return Err(Integrity(spec.id));
            }
            let shard: Payload = serde_json::from_slice(raw).map_err(|_| Malformed)?;
            if shard.schema != schema || shard.snapshot != m.snapshot {
                return Err(IncompatibleVersion);
            }
            if shard.id != spec.id || shard.neighbor != spec.neighbor {
                return Err(WrongNeighbor);
            }
            if shard.profiles != spec.profiles || shard.bounds != spec.bounds {
                return Err(Coverage);
            }
            if shard.nodes.len() > MAX_NODES || shard.edges.len() > MAX_EDGES {
                return Err(Limit);
            }
            if shard.nodes.is_empty() || shard.edges.is_empty() {
                return Err(InvalidTopology);
            }
            let mut local = BTreeSet::new();
            for node in shard.nodes {
                if node.id == 0 || !local.insert(node.id) {
                    return Err(InvalidTopology);
                }
                if !spec.bounds.contains(node) {
                    return Err(Coverage);
                }
                // Adjacent closed rectangles intersect only at the seam.
                // A repeated ID must be an explicit portal, at identical E7.
                if let Some(prior) = points.insert(node.id, node) {
                    if prior != node || !portals.contains(&node.id) {
                        return Err(PortalMismatch);
                    }
                    shared.insert(node.id);
                }
            }
            for link in shard.edges {
                let access = link.flags & PROFILES;
                if link.id == 0
                    || link.from == link.to
                    || !local.contains(&link.from)
                    || !local.contains(&link.to)
                    || access == 0
                    || access & !spec.profiles != 0
                    || link.flags & !KNOWN_FLAGS != 0
                    || links.insert(link.id, link).is_some()
                {
                    return Err(InvalidTopology);
                }
            }
        }
        if shared != portals {
            return Err(PortalMismatch);
        }
        let nodes: Vec<_> = points.keys().copied().collect();
        let coords: Vec<_> = points.into_values().map(Point::graph_node).collect();
        let mut edges = Vec::with_capacity(links.len());
        let mut directed = Vec::with_capacity(links.len());
        for (id, link) in links {
            let from = nodes
                .binary_search(&link.from)
                .map_err(|_| InvalidTopology)?;
            let to = nodes.binary_search(&link.to).map_err(|_| InvalidTopology)?;
            let (start, end) = (coords[from], coords[to]);
            let d = haversine_m(start.lat, start.lon, end.lat, end.lon);
            if !(0.1..=2000.).contains(&d) {
                return Err(InvalidTopology);
            }
            edges.push(id);
            directed.push(GraphEdge {
                from: from as u32,
                to: to as u32,
                dist_m: d as f32,
                flags: link.flags,
                hw_code: link.hw_code,
                name_id: 0,
            });
        }
        let mut pair = Self {
            turns: None,
            graph: RoutingGraph::from_raw(coords, directed, vec![String::new()]),
            nodes,
            edges,
            profiles: a.profiles & b.profiles,
            snapshot: m.snapshot,
        };
        if let Some(rules) = m.turns {
            pair.turns = Some(Turns::compile(&pair, rules)?);
        }
        Ok(pair)
    }

    /// Query exact graph anchors. Unsupported modes and disconnected
    /// components fail explicitly rather than returning a line over water.
    pub fn route(&self, profile: TravelProfile, from: u64, to: u64) -> Result<Path, PackError> {
        self.query(profile, from, to, None)
    }

    /// Continue a non-initial leg with the actual directed edge that ended
    /// at `from`. Its distance/cost is not charged a second time. Only v2.
    pub fn route_after(
        &self,
        profile: TravelProfile,
        from: u64,
        to: u64,
        incoming: u64,
    ) -> Result<Path, PackError> {
        if self.turns.is_none() {
            return Err(PackError::IncompatibleVersion);
        }
        self.query(profile, from, to, Some(incoming))
    }

    fn query(
        &self,
        profile: TravelProfile,
        from: u64,
        to: u64,
        incoming: Option<u64>,
    ) -> Result<Path, PackError> {
        let required = match profile {
            TravelProfile::Walk => FLAG_WALK_ALLOWED,
            TravelProfile::Bike => FLAG_BIKE_ALLOWED,
        };
        if self.profiles & required == 0 {
            return Err(PackError::ProfileUnavailable);
        }
        let index = |id| {
            self.nodes
                .binary_search(&id)
                .map(|i| i as u32)
                .map_err(|_| PackError::UnknownAnchor(id))
        };
        let (i, j) = (index(from)?, index(to)?);
        if i == j {
            return Err(PackError::SameAnchor);
        }
        let (profile_cost, ns, es) = if let Some(turns) = &self.turns {
            let prior = incoming
                .map(|id| {
                    let k = self
                        .edges
                        .binary_search(&id)
                        .map_err(|_| PackError::InvalidIncoming)?;
                    let e = &self.graph.edges[k];
                    if e.to != i || !RoutingGraph::edge_allowed(e, profile) {
                        return Err(PackError::InvalidIncoming);
                    }
                    Ok(k as u32)
                })
                .transpose()?;
            turns.solve(&self.graph, profile, i, j, prior)
        } else {
            self.graph.solve_path(profile, i, j, false, true)
        }
        .ok_or(PackError::Unreachable)?;
        let meters = es
            .iter()
            .map(|&e| f64::from(self.graph.edges[e as usize].dist_m))
            .sum();
        Ok(Path {
            snapshot: self.snapshot,
            profile_cost,
            meters,
            node_ids: ns.into_iter().map(|i| self.nodes[i as usize]).collect(),
            edge_ids: es.into_iter().map(|i| self.edges[i as usize]).collect(),
        })
    }
}
