//! Directed via-node turns. State is the exact edge just used, never only
//! the junction. Stable IDs from both cells resolve in the same sorted table.
use super::{haversine_m, Corridor, PackError, RoutingGraph, TravelProfile};
use serde::{Deserialize, Deserializer};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    relation_id: u64,
    from_edge: u64,
    via_node: u64,
    to_edge: u64,
    tags: Tags,
}

// No permissive catch-all for unsupported conditions, vehicle modes,
// deprecated type=restriction:* forms, or ambiguous/duplicate members.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tags {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, deserialize_with = "nonnull")]
    restriction: Option<String>,
    #[serde(default, rename = "restriction:bicycle", deserialize_with = "nonnull")]
    bicycle: Option<String>,
    #[serde(default, rename = "restriction:foot", deserialize_with = "nonnull")]
    foot: Option<String>,
    #[serde(default, deserialize_with = "nonnull")]
    except: Option<String>,
}

pub(super) fn nonnull<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl Tags {
    fn policy(&self) -> Result<(TravelProfile, bool, bool), PackError> {
        use PackError::UnsupportedTurn;
        use TravelProfile::{Bike, Walk};
        if self.kind != "restriction" {
            return Err(UnsupportedTurn);
        }
        let (profile, name) = match (&self.restriction, &self.bicycle, &self.foot) {
            (Some(s), None, None) | (None, Some(s), None) => (Bike, s),
            (None, None, Some(s)) => (Walk, s),
            _ => return Err(UnsupportedTurn),
        };
        // The directed members, not a guessed bearing, identify the turn.
        let only = match name.as_str() {
            "no_left_turn" | "no_right_turn" | "no_straight_on" => false,
            "only_left_turn" | "only_right_turn" | "only_straight_on" => true,
            _ => return Err(UnsupportedTurn),
        };
        let mut exempt = false;
        if let Some(list) = &self.except {
            if self.restriction.is_none() {
                return Err(UnsupportedTurn);
            }
            let mut seen = BTreeSet::new();
            for mode in list.split(';').map(str::trim) {
                if !seen.insert(mode) {
                    return Err(UnsupportedTurn);
                }
                match mode {
                    "bicycle" => exempt = true,
                    "foot" | "motorcycle" | "bus" | "motorcar" | "moped" | "mofa" | "psv" => {}
                    _ => return Err(UnsupportedTurn),
                }
            }
        }
        Ok((profile, only, exempt))
    }
}

#[derive(Default)]
struct Outgoing {
    only: Option<u32>,
    forbidden: BTreeSet<u32>,
}

#[derive(Default)]
pub(super) struct Turns {
    by_entry: BTreeMap<(bool, u32), Outgoing>,
}

impl Turns {
    pub(super) fn compile(c: &Corridor, rules: Vec<Rule>) -> Result<Self, PackError> {
        use PackError::{InvalidTurn, Limit};
        if rules.is_empty() {
            return Err(InvalidTurn);
        }
        // Bound fan-out in the edge-expanded solver, not just raw edge count.
        if rules.len() > 128 || c.graph.adj_offsets.windows(2).any(|o| o[1] - o[0] > 64) {
            return Err(Limit);
        }
        let mut ids = BTreeSet::new();
        let mut turns = Self::default();
        for r in rules {
            if r.relation_id == 0 || !ids.insert(r.relation_id) {
                return Err(InvalidTurn);
            }
            let (profile, only, exempt) = r.tags.policy()?;
            let lookup = |id| c.edges.binary_search(&id).map_err(|_| InvalidTurn);
            let (in_id, out_id) = (lookup(r.from_edge)?, lookup(r.to_edge)?);
            let (a, b) = (c.graph.edges[in_id], c.graph.edges[out_id]);
            if a.to != b.from || c.nodes[a.to as usize] != r.via_node || a.from == b.to {
                return Err(InvalidTurn);
            }
            if exempt {
                continue;
            }
            if !RoutingGraph::edge_allowed(&a, profile) || !RoutingGraph::edge_allowed(&b, profile)
            {
                return Err(InvalidTurn);
            }
            let out = out_id as u32;
            let policy = turns
                .by_entry
                .entry((matches!(profile, TravelProfile::Bike), in_id as u32))
                .or_default();
            if only {
                if policy.only.is_some() || policy.forbidden.contains(&out) {
                    return Err(InvalidTurn);
                }
                policy.only = Some(out);
            } else {
                if policy.only == Some(out) || !policy.forbidden.insert(out) {
                    return Err(InvalidTurn);
                }
            }
        }
        Ok(turns)
    }

    fn permits(&self, bike: bool, incoming: u32, next: u32) -> bool {
        self.by_entry.get(&(bike, incoming)).is_none_or(|r| {
            r.only.is_none_or(|target| target == next) && !r.forbidden.contains(&next)
        })
    }

    pub(super) fn solve(
        &self,
        g: &RoutingGraph,
        profile: TravelProfile,
        start: u32,
        goal: u32,
        previous: Option<u32>,
    ) -> Option<(f64, Vec<u32>, Vec<u32>)> {
        let bike = matches!(profile, TravelProfile::Bike);
        // A separate initial state: no arbitrary approach on a fresh start.
        // An actual resumed leg retains its edge for the FIRST transition.
        let origin = g.edges.len() as u32;
        let mut best = vec![f64::INFINITY; g.edges.len() + 1];
        let mut parent = vec![origin; g.edges.len()];
        let mut queue = BinaryHeap::new();
        best[origin as usize] = 0.;
        queue.push(Item {
            rank: 0.,
            cost: 0.,
            state: origin,
        });
        let target = g.nodes[goal as usize];
        while let Some(Item { cost, state, .. }) = queue.pop() {
            if cost > best[state as usize] {
                continue;
            }
            let (u, prior) = if state == origin {
                (start, previous)
            } else {
                (g.edges[state as usize].to, Some(state))
            };
            if u == goal {
                let mut es = vec![];
                let mut cursor = state;
                while cursor != origin {
                    es.push(cursor);
                    cursor = parent[cursor as usize];
                }
                es.reverse();
                let ns = std::iter::once(start)
                    .chain(es.iter().map(|&e| g.edges[e as usize].to))
                    .collect();
                return Some((cost, ns, es));
            }
            let lo = g.adj_offsets[u as usize] as usize;
            let hi = g.adj_offsets[u as usize + 1] as usize;
            for &e in &g.adj_edges[lo..hi] {
                let link = &g.edges[e as usize];
                if !RoutingGraph::edge_allowed(link, profile)
                    || prior.is_some_and(|p| !self.permits(bike, p, e))
                {
                    continue;
                }
                let sum = cost + RoutingGraph::edge_cost(link, profile, false);
                if sum >= best[e as usize] {
                    continue;
                }
                best[e as usize] = sum;
                parent[e as usize] = state;
                let p = g.nodes[link.to as usize];
                // Same lower bound as the core; minimum edge multiplier 0.82.
                let h = 0.78 * haversine_m(p.lat, p.lon, target.lat, target.lon);
                queue.push(Item {
                    rank: sum + h,
                    cost: sum,
                    state: e,
                });
            }
        }
        None
    }
}

// All weights are finite by shard validation. Sorted stable edge IDs also
// break exact ties independently of catalog, rule and payload order.
#[derive(PartialEq)]
struct Item {
    rank: f64,
    cost: f64,
    state: u32,
}
impl Eq for Item {}
impl Ord for Item {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .rank
            .total_cmp(&self.rank)
            .then_with(|| other.cost.total_cmp(&self.cost))
            .then_with(|| other.state.cmp(&self.state))
    }
}
impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
