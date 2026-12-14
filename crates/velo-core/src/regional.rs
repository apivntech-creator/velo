//! Offline query window from a pinned VR01 road archive. No geographic
//! shortcuts: an OSM ID with identical E7 coordinates is the only merge key.
use crate::geo::haversine_m;
use crate::routing::{GraphEdge, GraphNode, RouteResult, RoutingGraph};
use crate::tracking::TravelProfile;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
pub const MAX_WINDOW: usize = 6 * 1024 * 1024;
type Checked<T> = Result<T, &'static str>;

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Checked<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or("truncated")?;
        self.0 = b;
        Ok(a)
    }
    fn u16(&mut self) -> Checked<usize> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()) as usize)
    }
    fn u32(&mut self) -> Checked<usize> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()) as usize)
    }
}
#[derive(Copy, Clone, PartialEq, Eq)]
struct Point {
    id: u64,
    x: i32,
    y: i32,
}
impl Point {
    fn xyz(self) -> GraphNode {
        GraphNode {
            lon: self.x as f64 / 1e7,
            lat: self.y as f64 / 1e7,
        }
    }
}
struct Road<'a> {
    name: &'a str,
    hw: u8,
    f: u16,
    r: u16,
    p: &'a [Point],
}

fn visit(data: &[u8], mut handle: impl FnMut(Road<'_>) -> Checked<()>) -> Checked<()> {
    if data.is_empty() || data.len() > MAX_WINDOW {
        return Err("window_size");
    }
    let mut all = Reader(data);
    let mut cells = HashSet::new();
    let mut run = Vec::new();
    let mut n = 0;
    while !all.0.is_empty() {
        let len = all.u32()?;
        let mut c = Reader(all.bytes(len)?);
        if c.bytes(4)? != b"VR01" {
            return Err("bad_schema");
        }
        let x = c.u16()? as i32;
        let y = c.u16()? as i32;
        if cells.len() >= 64 || !cells.insert((x, y)) || c.0.is_empty() {
            return Err("bad_cell");
        }
        while !c.0.is_empty() {
            let f = c.u16()? as u16;
            let r = c.u16()? as u16;
            let hw = c.bytes(1)?[0];
            let name_len = c.u16()?;
            let count = c.u16()?;
            let name = std::str::from_utf8(c.bytes(name_len)?).map_err(|_| "street_name")?;
            let valid = |flags: u16| flags == 0 || flags & 5 != 0 && flags & !0x375 == 0;
            if name_len > 480
                || !(2..=512).contains(&count)
                || !valid(f)
                || !valid(r)
                || f | r == 0
                || !(1..=10).contains(&hw)
            {
                return Err("bad_road");
            }
            n += count;
            if n > 240_000 {
                return Err("window_limit");
            }
            run.clear();
            for i in 0..count {
                let id = u64::from_le_bytes(c.bytes(8)?.try_into().unwrap());
                let px = c.u32()? as i32;
                let py = c.u32()? as i32;
                if id == 0
                    || !(990_000_000..=1_190_000_000).contains(&px)
                    || !(40_000_000..=250_000_000).contains(&py)
                    || (i + 1 < count && (px / 250000 != x || py / 250000 != y))
                {
                    return Err("bad_coord");
                }
                run.push(Point { id, x: px, y: py });
            }
            for p in run.windows(2) {
                let d = (p[0].x - p[1].x).abs().max((p[0].y - p[1].y).abs());
                if !(12..120_000).contains(&d) || p[0].id == p[1].id {
                    return Err("bad_segment");
                }
            }
            handle(Road {
                name,
                hw,
                f,
                r,
                p: &run,
            })?;
        }
    }
    Ok(())
}

fn graph(data: &[u8]) -> Checked<RoutingGraph> {
    let mut index = HashMap::new();
    let mut nodes: Vec<GraphNode> = vec![];
    let mut roads = Vec::new();
    let mut names = vec![String::new()];
    let mut strings = HashMap::new();
    visit(data, |road| {
        let name_id = if road.name.is_empty() {
            0
        } else if let Some(id) = strings.get(road.name) {
            *id
        } else {
            let id = names.len() as u32;
            names.push(road.name.to_owned());
            strings.insert(road.name.to_owned(), id);
            id
        };
        let mut last = None;
        for p in road.p {
            let b = p.xyz();
            let k = *index.entry(p.id).or_insert_with(|| {
                nodes.push(b);
                (nodes.len() - 1) as u32
            });
            if nodes[k as usize].lat != b.lat || nodes[k as usize].lon != b.lon {
                return Err("node_conflict");
            }
            if let Some(j) = last {
                let a = nodes[j as usize];
                let dist_m = haversine_m(a.lat, a.lon, b.lat, b.lon) as f32;
                for (from, to, flags) in [(j, k, road.f), (k, j, road.r)] {
                    if flags != 0 {
                        roads.push(GraphEdge {
                            from,
                            to,
                            flags,
                            dist_m,
                            name_id,
                            hw_code: road.hw,
                        });
                    }
                }
            }
            last = Some(k);
        }
        Ok(())
    })?;
    drop(index);
    drop(strings);
    Ok(RoutingGraph::from_raw(nodes, roads, names))
}

pub fn route(
    data: &[u8],
    profile: TravelProfile,
    origin: (f64, f64),
    target: (f64, f64),
) -> Checked<RouteResult> {
    let g = graph(data)?;
    let result = g.route_coordinates(profile, origin.0, origin.1, target.0, target.1);
    if result.ok {
        for ((lat, lon), anchor) in [
            (origin, result.coordinates.first()),
            (target, result.coordinates.last()),
        ] {
            let p = anchor.ok_or("empty")?;
            if haversine_m(lat, lon, p[1], p[0]) > 22. {
                return Err("off_road");
            }
        }
        if result.coordinates.len() > 16000 || result.maneuvers.len() > 2000 {
            return Err("route_limit");
        }
    }
    Ok(result)
}

/// Visible road centerlines only. This is not a basemap of buildings or
/// terrain, and display simplification never changes the routing graph.
pub fn roads(
    data: &[u8],
    profile: TravelProfile,
    lat: f64,
    lon: f64,
    zoom: f64,
) -> Checked<String> {
    if !lat.is_finite() || !lon.is_finite() || !zoom.is_finite() {
        return Err("bad_view");
    }
    let x = lon * 1e7;
    let y = lat * 1e7;
    let reach = (200000. * 2f64.powf(14. - zoom)).clamp(18000., 250000.);
    let mask = match profile {
        TravelProfile::Bike => 4,
        TravelProfile::Walk => 1,
    };
    let mut out = String::from("{\"type\":\"FeatureCollection\",\"features\":[");
    let mut first = true;
    let mut features = 0;
    visit(data, |road| {
        if out.len() > 2_000_000
            || features >= 5000
            || (road.f | road.r) & mask == 0
            || (zoom < 14. && road.hw < 7)
        {
            return Ok(());
        }
        if !road.p.windows(2).any(|p| {
            f64::from(p[0].x.min(p[1].x)) <= x + reach
                && f64::from(p[0].x.max(p[1].x)) >= x - reach
                && f64::from(p[0].y.min(p[1].y)) <= y + reach
                && f64::from(p[0].y.max(p[1].y)) >= y - reach
        }) {
            return Ok(());
        }
        if !first {
            out.push(',');
        }
        first = false;
        features += 1;
        let name = serde_json::to_string(road.name).map_err(|_| "name")?;
        write!(out,"{{\"type\":\"Feature\",\"properties\":{{\"n\":{},\"h\":{}}},\"geometry\":{{\"type\":\"LineString\",\"coordinates\":[",name,road.hw).unwrap();
        for (i, p) in road.p.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write!(out, "[{:.7},{:.7}]", p.x as f64 / 1e7, p.y as f64 / 1e7).unwrap();
        }
        out.push_str("]}}");
        Ok(())
    })?;
    out.push_str("]}");
    Ok(out)
}
