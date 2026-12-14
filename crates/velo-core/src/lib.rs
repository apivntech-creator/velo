pub mod camera;
pub mod geo;
pub mod geometry3d;
pub mod gpx;
pub mod replay;
pub mod regional;
pub mod routing;
pub mod shards;
pub mod tracking;
pub mod vietnam;

pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
